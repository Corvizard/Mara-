/// <reference types="vite/client" />

interface ImportMetaEnv {
  /** Set only for the mara-sync build (`--mode sync`, see .env.sync). */
  readonly VITE_MARA_SYNC?: string;
}
