/** Cut planning defaults (fix13a, C13-08). These are the values of Rust `PlanOptions::default()`
 * (beta-marker-plan `defaults`), which the CLI also uses; a Rust test reads this file and fails
 * when they differ. The cut plan form shows them; Rust decides with them. */
export const END_ALLOWANCE_MM = 20;
/** Cost of one more lay, as metres of fabric (spreading, end cuts, marker on the table, cutting set-up). */
export const LAY_COST_M = 1.5;
/** Fewest passes in one lay when the order allows it. */
export const MIN_PASSES_PER_LAY = 3;
/** A new marker stays only when it saves at least this many metres of fabric... */
export const MARKER_SAVING_M = 1.0;
/** ...and at least this percent of the plan's fabric. */
export const MARKER_SAVING_PCT = 0.5;

/** int13: the Small shop's own planning defaults (Rust `defaults::shop`, `PlanOptions::shop()`). A tailor buys cloth by
 * the metre and spreads a short lay in minutes: a lay costs little cloth, one layer is a normal lay, and each extra marker
 * is one more chalk guide. More ratios are offered because a short table needs many small mixed markers. */
export const SHOP_LAY_COST_M = 0.3;
export const SHOP_MIN_PASSES_PER_LAY = 1;
export const SHOP_MARKER_SAVING_M = 0.3;
export const SHOP_MARKER_SAVING_PCT = 0;
export const SHOP_MAX_CANDIDATES = 48;
