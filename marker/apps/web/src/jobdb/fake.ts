/** In-memory UI fixture only. Never use for production validation or calculations. */
import { emptyProject, type Engine, type Project } from './contract';
export function fakeEngine(sample: Project = emptyProject()): Engine {
    return async ({ project, command, user, now }) => {
        if (command.op === 'set_order_quantity') throw new Error('Quantity editing needs the Rust job database. This is a preview only.');
        const next = structuredClone(project);
        let data: unknown = null;
        if (command.op === 'open_project') {
            const imported = JSON.parse(command.json) as Project;
            imported.revision = project.revision + 1;
            return { project: imported, data: null };
        }
        if (command.op === 'open_sample')
            return { project: { ...structuredClone(sample), revision: project.revision + 1 }, data: null };
        if (command.op === 'put') {
            const old = next.records[command.id];
            next.records[command.id] = { ...command.entity, id: command.id, status: command.status, created_at: old?.created_at ?? now, updated_at: now, user, history: [...(old?.history ?? []), { at: now, user, action: 'put' }] };
            next.revision++;
        }
        if (command.op === 'delete') {
            delete next.records[command.id];
            next.revision++;
        }
        if (command.op === 'search')
            data = Object.values(next.records);
        if (command.op === 'totals') data = {ordered:0,planned:0,spread:0,cut:0,issued:0};
        if (command.op === 'progress')
            data = [];
        return { project: next, data };
    };
}
