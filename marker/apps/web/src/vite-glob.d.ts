/** fix16c: eager import.meta.glob with a query (the user manual's pictures as build URLs, manual.ts). */
interface ImportMeta { glob<T = string>(pattern: string | string[], options: { query?: string; import?: string; eager: true }): Record<string, T> }
