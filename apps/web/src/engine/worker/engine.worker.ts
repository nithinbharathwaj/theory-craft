import { expose } from "comlink";

import { createEngineImpl } from "./impl.ts";

expose(createEngineImpl());
