import { z } from "zod";

const record = {
  id: z.string().min(1),
  input: z.strictObject({ format: z.enum(["code", "xml"]), text: z.string() }).readonly(),
  createdAt: z.number(),
  updatedAt: z.number(),
};

export const SavedBuildSchema = z.discriminatedUnion("origin", [
  z
    .strictObject({
      ...record,
      origin: z.literal("import"),
      name: z.string().optional(),
      from: z.literal("planner").optional(),
    })
    .readonly(),
  z
    .strictObject({
      ...record,
      origin: z.literal("new"),
      name: z.string(),
      character: z
        .strictObject({
          className: z.string().min(1),
          ascendancyName: z.string().nullable(),
          level: z.number().int(),
        })
        .readonly(),
    })
    .readonly(),
]);

export type SavedBuild = z.infer<typeof SavedBuildSchema>;

export function parseSavedBuild(value: unknown): SavedBuild | undefined {
  const parsed = SavedBuildSchema.safeParse(value);
  return parsed.success ? parsed.data : undefined;
}

export type LibraryStorage = "persistent" | "session";

export interface BuildLibrary {
  storage(): Promise<LibraryStorage>;
  list(): Promise<readonly SavedBuild[]>;
  get(id: string): Promise<SavedBuild | undefined>;
  put(build: SavedBuild): Promise<void>;
  delete(id: string): Promise<void>;
}

export function createMemoryLibrary(): BuildLibrary {
  const builds = new Map<string, SavedBuild>();
  return {
    storage: () => Promise.resolve("session"),
    list: () => Promise.resolve([...builds.values()]),
    get: (id) => Promise.resolve(builds.get(id)),
    put: (build) => {
      builds.set(build.id, build);
      return Promise.resolve();
    },
    delete: (id) => {
      builds.delete(id);
      return Promise.resolve();
    },
  };
}
