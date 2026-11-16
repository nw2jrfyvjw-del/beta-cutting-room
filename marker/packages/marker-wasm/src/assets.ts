declare const __BETA_WASM_FILES__: Record<string, string> | undefined;
declare const __BETA_WASM_BYTES__: Record<string, number> | undefined;
export function engineByteSize(name: string): number { return typeof __BETA_WASM_BYTES__ === 'undefined' ? 0 : __BETA_WASM_BYTES__[name] ?? 0; }
/** The build gives every engine a content address. Node package tests use the plain files. */
export function engineUrl(name: string | URL, base: string | URL | undefined): URL {
  const files = typeof __BETA_WASM_FILES__ === 'undefined' ? {} : __BETA_WASM_FILES__;
  const url = new URL(name, base);
  const key = url.pathname.split('/').pop()!;
  if (!url.pathname.includes('/wasm/')) return url;
  if (typeof name === 'string' && name.startsWith('./') && base) {
    const parent = new URL(base).pathname.split('/').pop()!;
    if (!Object.keys(files).includes(parent) && !Object.values(files).includes(parent)) return url;
  }
  if (files[key]) url.pathname = url.pathname.slice(0, -key.length) + files[key];
  return url;
}
