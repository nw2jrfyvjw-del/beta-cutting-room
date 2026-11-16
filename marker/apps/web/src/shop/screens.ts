/** Every Shop screen after Home and the guide, in one chunk that loads after the first screen is drawn
 * (the first screen parses less on a slow phone). */
import { calcRoutes, photoRoutes, clothRoutes } from './flows';
import { resultRoute } from './result';
import type { Route } from './util';
export const routes: Record<string, Route> = { result: resultRoute, ...calcRoutes, ...photoRoutes, ...clothRoutes };
