/** fix16b (C16-09): the cheap check that this page's copy of the shared job database matches the server's.
 *
 * The same steps as `crates/beta-marker-jobdb/src/check.rs`: numbers by their 64-bit float bits, strings by their UTF-8
 * bytes, object members in any order, array items in order. Every change the server sends carries
 * `check: {revision, state, records}`; after applying it the page hashes the same records of its own copy and compares.
 * It catches mistakes, not attacks. */

const SEEDS = [0x811c9dc5, 0x2f1b3c4d];
const PRIME = 0x01000193;
const utf8 = new TextEncoder();
const f64 = new DataView(new ArrayBuffer(8));
const tags = { n: 0x6e, t: 0x74, f: 0x66, num: 0x23, str: 0x22, arr: 0x5b, obj: 0x7b, key: 0x6b, state: 0x73 };

function fmix(h: number): number {
  h ^= h >>> 16; h = Math.imul(h, 0x85ebca6b);
  h ^= h >>> 13; h = Math.imul(h, 0xc2b2ae35);
  return (h ^ (h >>> 16)) >>> 0;
}
function bytes(seed: number, tag: number, b: ArrayLike<number>): number {
  let h = Math.imul(seed ^ tag, PRIME);
  for (let i = 0; i < b.length; i++) h = Math.imul(h ^ b[i]!, PRIME);
  return fmix(h ^ b.length);
}
const EMPTY: number[] = [];
function value(seed: number, v: unknown): number {
  if (v === null || v === undefined) return bytes(seed, tags.n, EMPTY);
  if (v === true) return bytes(seed, tags.t, EMPTY);
  if (v === false) return bytes(seed, tags.f, EMPTY);
  if (typeof v === 'number') { f64.setFloat64(0, v, true); return bytes(seed, tags.num, new Uint8Array(f64.buffer)); }
  if (typeof v === 'string') return bytes(seed, tags.str, utf8.encode(v));
  if (Array.isArray(v)) {
    let h = bytes(seed, tags.arr, EMPTY);
    for (const x of v) h = fmix((h + value(seed, x) + 0x9e3779b9) >>> 0);
    return fmix(h ^ v.length);
  }
  let sum = 0, n = 0;
  for (const [k, x] of Object.entries(v as Record<string, unknown>)) { sum = (sum + member(seed, k, x)) >>> 0; n++; }
  return fmix(bytes(seed, tags.obj, EMPTY) ^ sum ^ n);
}
function member(seed: number, key: string, x: unknown): number {
  const h = value(seed, x);
  return fmix(bytes(seed, tags.key, utf8.encode(key)) ^ (((h << 16) | (h >>> 16)) >>> 0));
}
const hex = (n: number) => n.toString(16).padStart(8, '0');

/** The hash of some records (id and record; null for a deleted one), in any order: 16 hex digits. */
export function recordsHash(items: Iterable<[string, unknown]>): string {
  const list = Array.from(items);
  return SEEDS.map(seed => {
    let sum = 0;
    for (const [id, r] of list) sum = (sum + member(seed, id, r)) >>> 0;
    return hex(fmix(sum ^ list.length));
  }).join('');
}
/** The hash of a project version from its revision and last audit entry (the server's `state`). */
export function stateHash(tail: string): string {
  return SEEDS.map(seed => hex(bytes(seed, tags.state, utf8.encode(tail)))).join('');
}
