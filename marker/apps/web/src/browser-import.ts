import { loadMarkerImportCore, type MarkerImportCore, type Units } from '@beta/marker-wasm';
let core: Promise<MarkerImportCore> | undefined;
function load(): Promise<MarkerImportCore> {
  core ??= loadMarkerImportCore().catch(error => { core = undefined; throw error; });
  return core;
}
export async function browserImport(url: string, init?: RequestInit, loader = load): Promise<Response | null> {
  const route = new URL(url, 'http://beta.local');
  if (route.pathname !== '/api/import' || (init?.method ?? 'GET').toUpperCase() !== 'POST') return null;
  if ((route.searchParams.get('format') ?? 'dxf') !== 'dxf') return null;
  try {
    for (const key of ['format', 'units', 'pairs', 'width', 'rules_bytes']) {
      if (route.searchParams.getAll(key).length > 1) throw new Error(`Duplicate parameter: ${key}`);
    }
    const units = route.searchParams.get('units') ?? 'auto';
    const pairs = route.searchParams.get('pairs') ?? 'true'; // Same default as native serve and ImportOptions.
    if (!['auto', 'mm', 'cm', 'inch'].includes(units)) throw new Error('Units must be auto, mm, cm or inch');
    if (pairs !== 'true' && pairs !== 'false') throw new Error('Pairs must be true or false');
    const rulesBytes = route.searchParams.get('rules_bytes');
    if (rulesBytes !== null && !/^[1-9][0-9]*$/.test(rulesBytes)) throw new Error('rules_bytes must be a positive whole number');
    const bytes = new Uint8Array(await new Response(init?.body).arrayBuffer());
    const core = await loader(), options = { units: units as Units, pairs: pairs === 'true' };
    // Rust splits the body: the first rules_bytes bytes are the .RUL file, the rest the base-size DXF (C11-74).
    const report = core.importDxfBody ? core.importDxfBody(bytes, options, rulesBytes === null ? undefined : Number(rulesBytes))
      : rulesBytes === null ? core.importDxf(bytes, options)
      : core.importDxf(bytes.subarray(Number(rulesBytes)), options, new TextDecoder().decode(bytes.subarray(0, Number(rulesBytes))));
    return new Response(JSON.stringify({ report }), { headers: { 'Content-Type': 'application/json' } });
  } catch (error) {
    // A Rust panic traps the WebAssembly instance; never reuse it (C11-62).
    if (typeof WebAssembly !== 'undefined' && error instanceof WebAssembly.RuntimeError) core = undefined;
    const detail = error instanceof Error && 'detail' in error ? { detail: String((error as { detail: unknown }).detail) } : {};
    return new Response(JSON.stringify({ error: String(error instanceof Error ? error.message : error), ...detail }), {
      status: 400, headers: { 'Content-Type': 'application/json' },
    });
  }
}
