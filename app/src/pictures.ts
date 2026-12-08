// Backdrop pictures (plan 0024), kept in this device's IndexedDB: it allows far more than
// localStorage (about 5 MB for everything), so pictures can stay sharp on large screens.
// The theme in localStorage names them by id.

const DB = "mara-pictures";
const STORE = "pictures";
let opened: Promise<IDBDatabase> | null = null;

function db(): Promise<IDBDatabase> {
  opened ??= new Promise((resolve, reject) => {
    const req = indexedDB.open(DB, 1);
    req.onupgradeneeded = () => req.result.createObjectStore(STORE);
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
  return opened;
}

async function run<T>(mode: IDBTransactionMode, f: (s: IDBObjectStore) => IDBRequest<T>): Promise<T> {
  const d = await db();
  return new Promise((resolve, reject) => {
    const tx = d.transaction(STORE, mode);
    const req = f(tx.objectStore(STORE));
    tx.oncomplete = () => resolve(req.result);
    tx.onerror = tx.onabort = () => reject(tx.error ?? req.error);
  });
}

/** Keep `blob`; resolves to its new id. Fails when the device is out of room. */
export async function putPicture(blob: Blob): Promise<string> {
  const id = crypto.randomUUID();
  await run("readwrite", (s) => s.put(blob, id));
  return id;
}

export const getPicture = (id: string): Promise<Blob | undefined> => run("readonly", (s) => s.get(id) as IDBRequest<Blob | undefined>);

export const deletePicture = (id: string): Promise<undefined> => run("readwrite", (s) => s.delete(id));
