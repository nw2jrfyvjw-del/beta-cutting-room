import { engineUrl } from './assets';
import type {Job, MarkerResult, Mark, Pt} from './types';
export interface PlotTile { column:number; row:number; x_mm:number; y_mm:number; paper_width_mm:number; paper_length_mm:number }
export interface PlotPreview { pages:PlotTile[]; total_paper_length_mm:number }
/** Put this under job.meta.beta_title. Dates are explicit. Actual job ratio, mm units and build version override these display hints. */
export interface MarkerTitle { style:string; order:string; fabric:string; sizes:string; plies:number; date:string; units:string; version:string }
export interface ProductionTools {
  notch(kind:'slit'|'v'|'t'|'box'|'castle'|'u', anchor:Pt, direction:Pt, depth:number, width:number):Mark;
  drill(anchor:Pt, offset:Pt, radius:number):Mark;
  batchStep(state:BrowserBatch, command:BatchCommand):BrowserBatch;
  calibrate(profile:Partial<PlotterProfile>, expected:number, measured:Pt):PlotterProfile;
  calibrationSquare(mm:number):string;
  plotterHpgl(job:Job,result:MarkerResult,options:Record<string,unknown>,profile:Partial<PlotterProfile>):string;
  hpglCutter(job:Job,result:MarkerResult):{hpgl:string;travel:{before_mm:number;after_mm:number;order:number[]}};
  batchRows(state:BrowserBatch):BatchRow[];
  markerName(template:string, fields:Record<string,string>):string;
  parseLength(text:string, unit:'mm'|'cm'|'in'):number;
  formatLength(mm:number, unit:'mm'|'cm'|'in', decimals:number):string;
  formatInches(mm:number, denominator:8|16|32):string;
  plotPreview(job:Job, result:MarkerResult, options?:{pdf_tile_mm?:number; marks?:boolean; labels?:boolean}):PlotPreview;
}
export async function loadProductionTools(moduleUrl: string | URL = engineUrl('wasm/beta_marker_wasm.js', document.baseURI)):Promise<ProductionTools> {
  const url = engineUrl(String(moduleUrl),document.baseURI).href;
  const raw = await import(/* @vite-ignore */ url);
  await raw.default({module_or_path:engineUrl('./beta_marker_wasm_bg.wasm',url)});
  return {
    notch:(k,a,d,h,w)=>JSON.parse(raw.production_notch(k,JSON.stringify(a),JSON.stringify(d),h,w)),
    drill:(a,o,r)=>JSON.parse(raw.production_drill(JSON.stringify(a),JSON.stringify(o),r)),
    batchStep:(s,c)=>JSON.parse(raw.production_batch_step(JSON.stringify(s),JSON.stringify(c))),
    calibrate:(p,e,m)=>JSON.parse(raw.production_calibrate(JSON.stringify(p),e,JSON.stringify(m))),
    calibrationSquare:mm=>raw.production_calibration_square(mm),
    plotterHpgl:(j,r,o,p)=>raw.production_plotter_hpgl(JSON.stringify(j),JSON.stringify(r),JSON.stringify(o),JSON.stringify(p)),
    hpglCutter:(j,r)=>JSON.parse(raw.production_hpgl_cutter(JSON.stringify(j),JSON.stringify(r))),
    batchRows:s=>JSON.parse(raw.production_batch_rows(JSON.stringify(s))),
    markerName:(t,f)=>raw.production_name(t,JSON.stringify(f)),
    parseLength:(t,u)=>raw.production_parse_length(t,u),
    formatLength:(m,u,d)=>raw.production_format_length(m,u,d),
    formatInches:(m,d)=>raw.production_format_inches(m,d),
    plotPreview:(j,r,o={})=>JSON.parse(raw.production_plot_preview(JSON.stringify(j),JSON.stringify(r),JSON.stringify(o))),
  };
}

export interface BatchItem { id:string; job:Job; options:ProductionNestOptions; status:'queued'|'running'|'completed'|'failed'|'approved'; result:MarkerResult|null; error:string|null }
export interface BrowserBatch { paused:boolean; items:BatchItem[] }
export type BatchCommand = {kind:'add'; id:string; job:Job; options:ProductionNestOptions} | {kind:'begin'|'retry'|'approve'|'remove';id:string} | {kind:'finish';id:string;result:MarkerResult} | {kind:'fail';id:string;error:string} | {kind:'pause'|'resume'|'recover'};

/** Save this portable JSON with the job database. Calibration test uses a fresh profile. */
export interface PlotterProfile { name:string; paper_width_mm:number; origin_mm:Pt; scale_xy:Pt; pens:[number,number,number]; rotate:boolean; pdf_tile_mm:number|null }
/** Existing report engine, now available through loadCutRoomCore().request().
 * POST /api/production/report -> JSON pack plus marker_efficiency (fraction or null)
 * POST /api/production/report/pdf or /xlsx -> bytes
 * POST /api/production/report/csv -> JSON map of filename to CSV text
 * Optional measured stock fields use existing Rust ReportInput; omit for a quote.
 */
export interface ProductionReportInput {
  meta:{po:string;buyer:string;style:string;colour:string;fabric:string;date:string;prepared_by:string;approved_by:string};
  job:Job; plan:import('./types').CutPlan; gsm:number; currency:string; price_per_m:number; lay_cost:number; purchase_wastage_pct:number;
}

export interface BatchRow {id:string;name:string;status:BatchItem["status"];error:string|null;length_mm:number|null;pass_length_mm?:number|null;efficiency:number|null;useful_yield:number|null;pieces:number;runtime_s:number|null}

/** Stable pool contract from nest9. Explicit time_limit_s overrides preset time. */
export type ProductionNestOptions = import('./nest').BrowserNestOptions & {cores?:number;preset?:'quick'|'production'|'overnight'};
