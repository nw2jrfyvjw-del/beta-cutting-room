/** Vite splits each file matched by import.meta.glob into its own chunk that loads on demand. */
interface ImportMeta { glob<T = unknown>(pattern: string | string[]): Record<string, () => Promise<T>> }
