// The demo video script as data. One source for narration (TTS), captions, the recorder and the editor.
// The 0.8 launch is a separate edit: launch8.mjs consumes the following script.
export { social as launchSocial, walkthrough as launchWalkthrough } from './launch-scenes.mjs';
// Each scene is recorded in one "take": a title card page, the desktop app, or the phone app.
// Each beat is one narration line and one caption (2 lines at most). The recorder runs the beat's action
// when the line starts, then waits until the line (plus `gap`) is over, or longer when `min` asks for it.
//   say  - what the voice says (spelled out for the speech engine)
//   en   - English caption (defaults to `say`)
//   act  - recorder action name (record.mjs), or a card step number for card takes
//   min  - shortest beat length in seconds (for slow app actions such as nesting)
//   teaser - true when this beat is also used in the 60-second vertical teaser

export const SITE_URL = 'https://sohitqwer-del.github.io/beta-cutting-room/';
export const REPO_URL = 'https://github.com/sohitqwer-del/beta-cutting-room';
export const SITE_SHORT = 'sohitqwer-del.github.io/beta-cutting-room';
export const REPO_SHORT = 'github.com/sohitqwer-del/beta-cutting-room';

/** Gap after each narration line, in seconds. */
export const GAP = 0.35;

export const scenes = [
  {
    id: 'hook', take: 'card', card: 'hook', clip: null, vertical: true,
    beats: [
      { say: 'Save fabric on every marker.', act: 1, teaser: true },
      { say: 'BETA Cutting Room is free and open source. It runs in your own factory.', act: 2, teaser: true },
    ],
 },
  {
    id: 'basics', take: 'card', card: 'basics', section: 'The basics', clip: 'basics',
    beats: [
      { say: 'A garment is cut from flat shapes, called pattern pieces.', act: 1 },
      { say: 'A marker is the cutting plan: all the pieces, laid on the fabric width.', act: 2 },
      { say: 'Pieces closer together make a shorter marker, and use less fabric.', act: 3, teaser: true },
      { say: 'For example: 10 centimetres shorter, on 50 layers, saves 5 metres.', en: 'Example: 10 cm shorter, on 50 layers, saves 5 metres of fabric.', act: 4, teaser: true },
      { say: 'At 150 rupees a metre, that is 750 rupees, on one lay.', en: 'At ₹150 a metre, that is ₹750 saved on one lay.', act: 5, teaser: true },
      { say: 'CAD software makes this layout for you, and checks it.', act: 6 },
    ],
 },
  {
    id: 'problem', take: 'card', card: 'problem', clip: null,
    beats: [
      { say: 'Many units still mark by hand, with chalk. And commercial CAD is expensive.', act: 1 },
    ],
 },
  {
    id: 'marker', take: 'app', section: 'Marker', clip: 'marker',
    beats: [
      { say: 'This is BETA Marker, with a demo shirt.', act: 'markerDemo' },
      { say: 'Set the fabric width: 1500 millimetres.', en: 'Set the fabric width: 1500 mm.', act: 'markerWidth' },
      { say: 'Set the size ratio: garments of each size.', act: 'markerRatio' },
      { say: 'Press Nest. BETA places every piece for you.', act: 'markerNest' },
      { say: 'It tries many layouts, and shows the best so far.', act: 'markerWait', min: 4, teaser: true },
      { say: 'The result: marker length, and efficiency.', act: 'markerResult', teaser: true },
      { say: 'Every marker is checked: no overlaps, and the grain is right.', act: 'markerChecks' },
      { say: 'Then export a PDF, or a plotter file.', act: 'markerExport' },
    ],
 },
  {
    id: 'cutplan', take: 'app', section: 'Cut plan', clip: 'cutplan',
    beats: [
      { say: 'Cut plan turns an order into lays.', act: 'planOpen' },
      { say: 'Enter garments per size, and the highest ply.', act: 'planFill' },
      { say: 'BETA works out the lays, the plies, and the metres of fabric.', act: 'planRun', min: 3 },
    ],
 },
  {
    id: 'floor', take: 'app', section: 'Rolls, spreading, bundles', clip: 'cutplan',
    beats: [
      { say: 'Record each fabric roll and check it.', act: 'rolls' },
      { say: 'Print a spreading sheet for each lay.', act: 'spreading' },
      { say: 'Make bundles, with a QR ticket for every bundle.', act: 'bundles' },
    ],
 },
  {
    id: 'quick', take: 'phone', section: 'Photo to marker', clip: 'quick',
    beats: [
      { say: 'No CAD files? Use Quick Marker on your phone.', act: 'quickStart', teaser: true },
      { say: 'Photograph the paper pieces, with an A4 sheet for size.', act: 'quickPhoto', teaser: true },
      { say: 'BETA finds the outlines. You check and name each piece.', act: 'quickReview' },
      { say: 'Enter the fabric width and the number of garments.', act: 'quickOrder' },
      { say: 'Then BETA makes the marker.', act: 'quickNest', min: 3, teaser: true },
      { say: 'Print it on A4 sheets, use a chalk guide, or a projector.', act: 'quickUse', teaser: true },
    ],
 },
  {
    id: 'pattern', take: 'app', section: 'Pattern', clip: 'pattern',
    beats: [
      { say: 'BETA Pattern grades a pattern into all sizes.', act: 'patternGrade', min: 5 },
      { say: 'Seam checks show if two seams that join have the same length.', act: 'patternSeams', min: 5 },
      { say: 'Export DXF files for your CAD, or print the pieces full size.', act: 'patternOutput', min: 4 },
    ],
 },
  {
    id: 'proof', take: 'card', card: 'proof', section: 'Honest numbers', clip: null,
    beats: [
      { say: 'Is it good? We test it in public.', act: 1 },
      { say: "On 300 tasks from Lectra's open data, at 60 seconds each, BETA was 0.73 points below Lectra on average, and 1.22 at the median.", en: '300 Lectra tasks, 60 s each: BETA was 0.73 points below Lectra on average, 1.22 below at the median.', act: 2 },
      { say: '84 wins, 12 ties, 204 losses. Close, but not better yet.', act: 3 },
      { say: 'And every marker is checked before export.', act: 4 },
    ],
 },
  {
    id: 'feedback', take: 'app', clip: null,
    beats: [
      { say: 'Found a problem? Press Feedback, and tell us.', act: 'feedback' },
    ],
 },
  {
    id: 'close', take: 'card', card: 'close', clip: null, vertical: true,
    beats: [
      { say: 'BETA is free, works offline, and your data stays in your factory.', act: 1 },
      { say: 'It is a young project, made for fun with modern AI tools. We need your help.', act: 2 },
      { say: 'Try it now in your browser, on our website.', en: 'Try it now in your browser: sohitqwer-del.github.io/beta-cutting-room', act: 3, min: 5, teaser: true },
    ],
 },
];

/** Flat list of beats with stable ids, e.g. "marker-3". */
export function allBeats() {
  return scenes.flatMap((s) => s.beats.map((b, i) => ({ ...b, id: `${s.id}-${i + 1}`, scene: s.id, index: i, en: b.en ?? b.say })));
}

/** Feature clips for the Help page: name -> scene ids. */
export function clips() {
  const out = {};
  for (const s of scenes) if (s.clip) (out[s.clip] ??= []).push(s.id);
  return out;
}
