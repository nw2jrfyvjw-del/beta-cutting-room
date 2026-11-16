import {afterEach,beforeEach,describe,expect,it,vi} from 'vitest';
const mocks=vi.hoisted(()=>({restore:vi.fn(),open:vi.fn(),parse:vi.fn(),reload:vi.fn(),problem:vi.fn()}));
vi.mock('./browser-store',()=>({restoreBackup:mocks.restore,backupProblem:mocks.problem,makeBackup:vi.fn(),backupFileName:()=> 'backup.json'}));
vi.mock('./library/jobdb',()=>({jobDb:{openProject:mocks.open},sharedJobDb:()=>false}));
vi.mock('./jobdb',()=>({loadJobDbWasm:async()=>({jobdb_open:mocks.parse})}));
import {restoreBackupFile} from './static-mode';
const file=(database:unknown)=>new File([JSON.stringify({format:'beta-cutting-room.backup/v1',local:{},records:{},...(database?{job_database:database}:{})})],'project.json');
describe('whole-app backup validation order',()=>{
 it('refuses a file that is not a project file in plain words, before any question (C11-51)',async()=>{
  const say=vi.fn(),confirm=vi.fn(()=>true);vi.stubGlobal('window',{confirm,location:{reload:mocks.reload}});
  await restoreBackupFile(new File(['not json'],'x.betajob'),say);
  await restoreBackupFile(new File([JSON.stringify({hello:1})],'y.json'),say);
  expect(confirm).not.toHaveBeenCalled();expect(mocks.restore).not.toHaveBeenCalled();
  expect(say).toHaveBeenNthCalledWith(1,expect.stringMatching(/^x\.betajob is not a BETA project file/),true);
  expect(say).toHaveBeenNthCalledWith(2,expect.stringMatching(/^y\.json is not a BETA project file/),true);
 });
 beforeEach(()=>{vi.clearAllMocks();mocks.problem.mockReturnValue(null);mocks.restore.mockResolvedValue(2);mocks.open.mockResolvedValue(undefined);mocks.parse.mockReturnValue('{}');vi.stubGlobal('window',{confirm:()=>true,location:{reload:mocks.reload}});});
 afterEach(()=>vi.unstubAllGlobals());
 it('rejects an invalid job project before replacing legacy work',async()=>{
  mocks.parse.mockImplementation(()=>{throw new Error('Unsupported project schema');});mocks.open.mockRejectedValue(new Error('Unsupported project schema'));
  const say=vi.fn();await restoreBackupFile(file({schema_version:999}),say);
  expect(mocks.restore).not.toHaveBeenCalled();expect(mocks.reload).not.toHaveBeenCalled();// fix14b (C14-16): a readable file is never called damaged; the reason is named.
  expect(say).toHaveBeenCalledWith(expect.stringMatching(/project\.json cannot be opened: .*Unsupported project schema.*Nothing was changed/),true);
 });
 it('checks the canonical project before applying a valid whole-app backup',async()=>{
  await restoreBackupFile(file({schema_version:1}),vi.fn());
  expect(mocks.parse).toHaveBeenCalledTimes(1);expect(mocks.restore).toHaveBeenCalledTimes(1);expect(mocks.open).toHaveBeenCalledTimes(1);
  expect(mocks.parse.mock.invocationCallOrder[0]).toBeLessThan(mocks.restore.mock.invocationCallOrder[0]!);expect(mocks.reload).toHaveBeenCalledTimes(1);
 });
 it('migrates old floor backups into the canonical project before reload',async()=>{
  const floor={version:1,orders:[],register:{rolls:[]},lays:[],issues:[]};
  const old=new File([JSON.stringify({format:'beta-cutting-room.backup/v1',local:{'beta-floor-v1':JSON.stringify(floor)},records:{}})],'old.json');
  await restoreBackupFile(old,vi.fn());
  expect(mocks.parse).toHaveBeenCalledTimes(1);expect(mocks.open).toHaveBeenCalledTimes(1);
  const blob=mocks.open.mock.calls[0]![0] as Blob;
  expect(JSON.parse(await blob.text()).floor).toEqual(floor);
  expect(mocks.parse.mock.invocationCallOrder[0]).toBeLessThan(mocks.restore.mock.invocationCallOrder[0]!);
 });
 it('keeps support for old backups without a job database',async()=>{await restoreBackupFile(file(null),vi.fn());expect(mocks.parse).not.toHaveBeenCalled();expect(mocks.open).not.toHaveBeenCalled();expect(mocks.reload).toHaveBeenCalledTimes(1);});
 // fix15a (C15-23): the browser part is checked before the question; a file with only a job database opens it.
 it('refuses a bad browser part before the question, and opens a job-database-only file without it',async()=>{
  const confirm=vi.fn(()=>true);vi.stubGlobal('window',{confirm,location:{reload:mocks.reload}});
  mocks.problem.mockReturnValue('This is not a BETA Cutting Room backup file.');
  const say=vi.fn();
  await restoreBackupFile(new File([JSON.stringify({format:'beta-cutting-room.backup/v1',local:'bad',job_database:{schema_version:1}})],'half.json'),say);
  expect(confirm).not.toHaveBeenCalled();expect(mocks.restore).not.toHaveBeenCalled();expect(mocks.open).not.toHaveBeenCalled();
  expect(say).toHaveBeenCalledWith(expect.stringMatching(/half\.json cannot be opened: This is not a BETA Cutting Room backup file\. Nothing was changed/),true);
  mocks.problem.mockReturnValue(null);
  await restoreBackupFile(new File([JSON.stringify({format:'beta-cutting-room.backup/v1',job_database:{schema_version:1}})],'db.json'),vi.fn());
  expect(mocks.restore).not.toHaveBeenCalled();expect(mocks.open).toHaveBeenCalledTimes(1);expect(mocks.reload).toHaveBeenCalledTimes(1);
 });
});
