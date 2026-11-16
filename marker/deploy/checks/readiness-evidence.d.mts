export function sourceFingerprint(root:string):{sha256:string;files:number};
export function evidenceDigest(matrix:unknown):string;
export function readinessMarkdown(report:unknown):string;
export function readinessHtml(report:unknown):string;
export function verifyReadiness(root:string,options?:{builtAssets?:boolean}):string[];
export const CONDITIONS:string[];
export function profileSettings(condition:string):{kbps:number;latencyMs:number;cpuRate:number;restartedWarmedProfile:boolean};
export function profileRows(report:unknown):Array<{mode:string;condition:string;label:string;profile:string;beforeBytes:string;beforeTime:string;afterBytes:string;afterTime:string}>;
