//! Serializable browser queue state. The host persists each transition before work.
use anyhow::{Result, ensure};
use beta_marker_core::{Job, MarkerResult};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum BatchStatus {
    Queued,
    Running,
    Completed,
    Failed,
    Approved,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchItem {
    pub id: String,
    pub job: Job,
    pub options: serde_json::Value,
    pub status: BatchStatus,
    pub result: Option<MarkerResult>,
    pub error: Option<String>,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BrowserBatch {
    pub paused: bool,
    pub items: Vec<BatchItem>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BatchCommand {
    Add {
        id: String,
        job: Job,
        options: serde_json::Value,
    },
    Remove {
        id: String,
    },
    Begin {
        id: String,
    },
    Finish {
        id: String,
        result: MarkerResult,
    },
    Fail {
        id: String,
        error: String,
    },
    Retry {
        id: String,
    },
    Approve {
        id: String,
    },
    Pause,
    Resume,
    Recover,
}
/// Recovery returns interrupted work to queued. Approval requires independent validation.
pub fn batch_step(mut state: BrowserBatch, command: BatchCommand) -> Result<BrowserBatch> {
    use BatchCommand::*;
    use BatchStatus as S;
    match command {
        Add { id, job, options } => {
            ensure!(
                !id.is_empty() && !state.items.iter().any(|i| i.id == id),
                "Batch id is empty or duplicated."
            );
            ensure!(
                beta_marker_core::check_job(&job).is_empty(),
                "Batch job is invalid."
            );
            state.items.push(BatchItem {
                id,
                job,
                options,
                status: S::Queued,
                result: None,
                error: None,
            });
        }
        Pause => state.paused = true,
        Resume => state.paused = false,
        Recover => {
            state.paused = true;
            for i in &mut state.items {
                if i.status == S::Running {
                    i.status = S::Queued;
                }
            }
        }
        Remove { id } => {
            let index = state
                .items
                .iter()
                .position(|i| i.id == id)
                .ok_or_else(|| anyhow::anyhow!("Unknown batch item."))?;
            ensure!(
                state.items[index].status == S::Queued,
                "Only queued items can be removed."
            );
            state.items.remove(index);
        }
        Begin { id } => {
            ensure!(
                !state.paused && !state.items.iter().any(|i| i.status == S::Running),
                "Batch is paused or busy."
            );
            let i = state
                .items
                .iter_mut()
                .find(|i| i.id == id)
                .ok_or_else(|| anyhow::anyhow!("Unknown batch item."))?;
            ensure!(i.status == S::Queued, "Only queued items can start.");
            i.status = S::Running;
        }
        other => {
            let id = match &other {
                Finish { id, .. } | Fail { id, .. } | Retry { id } | Approve { id } => id,
                _ => unreachable!(),
            };
            let i = state
                .items
                .iter_mut()
                .find(|i| &i.id == id)
                .ok_or_else(|| anyhow::anyhow!("Unknown batch item."))?;
            match other {
                Finish { result, .. } => {
                    ensure!(i.status == S::Running, "Item is not running.");
                    ensure!(
                        beta_marker_core::validate(&i.job, &result).ok,
                        "Marker did not pass validation."
                    );
                    i.result = Some(result);
                    i.error = None;
                    i.status = S::Completed;
                }
                Fail { error, .. } => {
                    ensure!(i.status == S::Running, "Item is not running.");
                    i.error = Some(error);
                    i.status = S::Failed;
                }
                Retry { .. } => {
                    ensure!(i.status == S::Failed, "Only failed items can retry.");
                    i.error = None;
                    i.result = None;
                    i.status = S::Queued;
                }
                Approve { .. } => {
                    ensure!(
                        i.status == S::Completed,
                        "Only completed items can be approved."
                    );
                    ensure!(
                        i.result
                            .as_ref()
                            .is_some_and(|r| beta_marker_core::validate(&i.job, r).ok),
                        "Marker did not pass validation."
                    );
                    i.status = S::Approved;
                }
                _ => unreachable!(),
            }
        }
    }
    Ok(state)
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchRow {
    pub id: String,
    pub name: String,
    pub status: BatchStatus,
    pub error: Option<String>,
    pub length_mm: Option<f64>,
    pub pass_length_mm: Option<f64>,
    pub efficiency: Option<f64>,
    pub useful_yield: Option<f64>,
    pub pieces: usize,
    pub runtime_s: Option<f64>,
}
/// Result table uses fresh metrics rather than trusting result metadata.
pub fn batch_rows(state: &BrowserBatch) -> Vec<BatchRow> {
    state
        .items
        .iter()
        .map(|i| {
            let metrics = i.result.as_ref().map(|r| {
                beta_marker_core::compute_metrics(
                    &beta_marker_core::rules::effective_job(&i.job),
                    &r.placements,
                )
            });
            BatchRow {
                id: i.id.clone(),
                name: i.job.name.clone(),
                status: i.status.clone(),
                error: i.error.clone(),
                length_mm: metrics.as_ref().map(|m| m.length),
                pass_length_mm: metrics
                    .as_ref()
                    .map(|m| beta_marker_core::rules::marker_pass_length_mm(&i.job, m.length)),
                efficiency: metrics.as_ref().map(|m| m.efficiency),
                useful_yield: metrics.as_ref().map(|m| m.useful_yield),
                pieces: i.result.as_ref().map_or(0, |r| r.placements.len()),
                runtime_s: i.result.as_ref().map(|r| r.runtime_s),
            }
        })
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn remove_only_queued_items() {
        let job: Job = serde_json::from_value(serde_json::json!({"format":"beta-marker.job/v1","name":"Removal","fabric":{"width":100},"pieces":[{"id":"p","name":"Panel","quantity":1,"outline":[[0,0],[20,0],[20,10],[0,10]]}]})).unwrap();
        let state = batch_step(
            BrowserBatch::default(),
            BatchCommand::Add {
                id: "a".into(),
                job,
                options: serde_json::json!({}),
            },
        )
        .unwrap();
        let remove = || BatchCommand::Remove { id: "a".into() };
        assert!(
            batch_step(
                state.clone(),
                BatchCommand::Remove {
                    id: "missing".into()
                }
            )
            .is_err()
        );
        for status in [
            BatchStatus::Running,
            BatchStatus::Completed,
            BatchStatus::Failed,
            BatchStatus::Approved,
        ] {
            let mut protected = state.clone();
            protected.items[0].status = status;
            assert!(batch_step(protected, remove()).is_err());
        }
        assert!(batch_step(state, remove()).unwrap().items.is_empty());
    }
    #[test]
    fn lifecycle_and_result_table() {
        let job:Job=serde_json::from_value(serde_json::json!({"format":"beta-marker.job/v1","name":"Batch rectangle","fabric":{"width":100},"pieces":[{"id":"p","name":"Panel","quantity":1,"outline":[[0,0],[20,0],[20,10],[0,10]]}]})).unwrap();
        let mut result:MarkerResult=serde_json::from_value(serde_json::json!({"format":"beta-marker.result/v1","job_name":"Batch rectangle","width":100,"length":20,"piece_area":200,"efficiency":0.1,"engine":"test","runtime_s":2,"warnings":[],"placements":[{"piece_id":"p","copy":0,"translate":[0,0],"rotation_deg":0,"mirrored":false}]})).unwrap();
        let metrics = beta_marker_core::compute_metrics(&job, &result.placements);
        result.useful_piece_area = metrics.useful_piece_area;
        result.useful_yield = metrics.useful_yield;
        result.surplus_copies = metrics.surplus_copies;
        let state = batch_step(
            BrowserBatch::default(),
            BatchCommand::Add {
                id: "a".into(),
                job,
                options: serde_json::json!({}),
            },
        )
        .unwrap();
        let state = batch_step(state, BatchCommand::Begin { id: "a".into() }).unwrap();
        assert!(batch_step(state.clone(), BatchCommand::Begin { id: "a".into() }).is_err());
        let state = batch_step(
            state,
            BatchCommand::Fail {
                id: "a".into(),
                error: "worker failed".into(),
            },
        )
        .unwrap();
        let state = batch_step(state, BatchCommand::Retry { id: "a".into() }).unwrap();
        let state = batch_step(state, BatchCommand::Begin { id: "a".into() }).unwrap();
        let mut invalid = result.clone();
        invalid.placements[0].translate = [0., 200.];
        assert!(
            batch_step(
                state.clone(),
                BatchCommand::Finish {
                    id: "a".into(),
                    result: invalid
                }
            )
            .is_err()
        );
        let state = batch_step(
            state,
            BatchCommand::Finish {
                id: "a".into(),
                result,
            },
        )
        .unwrap();
        let state = batch_step(state, BatchCommand::Approve { id: "a".into() }).unwrap();
        let rows = batch_rows(&state);
        assert_eq!(rows[0].length_mm, Some(20.));
        assert_eq!(rows[0].pass_length_mm, Some(60.));
        assert_eq!(rows[0].runtime_s, Some(2.));
        assert_eq!(rows[0].status, BatchStatus::Approved);
    }
}
