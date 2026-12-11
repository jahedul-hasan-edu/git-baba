import { defineConfig } from 'vitest/config';

export default defineConfig({
  test: {
    include: ['tests/**/*.test.ts'],
    environment: 'node',
    testTimeout: 30000,
    // `npm run record:units` records real calls to ported modules (tests/setup/recordUnits.ts).
    setupFiles: process.env.GB_RECORD_UNITS ? ['tests/setup/recordUnits.ts'] : [],
  },
});
