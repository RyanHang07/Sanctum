// The installed app's stand-in for devSeed.ts (see stubs/mockBackend.ts): release builds start
// empty, so seeding does nothing.

export const seedDevProfiles = (): Promise<void> => Promise.resolve();
export const seedDevPlanner = (): Promise<void> => Promise.resolve();
export const seedDevStats = (): void => undefined;
export const seedDevTrackers = (): Promise<void> => Promise.resolve();
