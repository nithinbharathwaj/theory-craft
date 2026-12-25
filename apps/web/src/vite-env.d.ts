/// <reference types="vite/client" />

interface ImportMetaEnv {
  readonly VITE_SUPPORT_URL?: string;
}

interface ImportMeta {
  readonly env: ImportMetaEnv;
}

declare const __APP_VERSION__: string;
declare const __APP_COMMIT__: string;
declare const __ASSETS_DIR__: string | null;
declare const __CLASS_ART_DIR__: string | null;
declare const __ENGINE_DATA_DIR__: string;
declare const __ENGINE_MANIFEST_SHA256__: string;
