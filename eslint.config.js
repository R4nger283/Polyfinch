import js from '@eslint/js';
import reactHooks from 'eslint-plugin-react-hooks';
import tseslint from 'typescript-eslint';

const tauriOnlyInPlatform = {
  group: ['@tauri-apps/*'],
  message: 'Only src/platform talks to the operating system.',
};
const tutorialIsObserver = {
  group: ['**/tutorial/**', '**/tutorial'],
  message: 'src/tutorial only watches; the other layers do not depend on it.',
};

export default tseslint.config(
  {
    ignores: [
      '**/target',
      'dist',
      '.vite',
      '**/pkg',
      'src/session/generated',
      'src-tauri',
      'test-results',
      'playwright-report',
    ],
  },
  js.configs.recommended,
  {
    files: ['**/*.{ts,tsx}'],
    extends: [tseslint.configs.recommendedTypeChecked, reactHooks.configs.flat.recommended],
    languageOptions: {
      parserOptions: { projectService: true, tsconfigRootDir: import.meta.dirname },
    },
  },
  {
    files: ['src/**/*.{ts,tsx}'],
    ignores: ['src/platform/**'],
    rules: {
      'no-restricted-imports': ['error', { patterns: [tauriOnlyInPlatform, tutorialIsObserver] }],
    },
  },
  {
    // The one place that knows both the interface and the lessons, and brings them together.
    files: ['src/main.tsx'],
    rules: { 'no-restricted-imports': ['error', { patterns: [tauriOnlyInPlatform] }] },
  },
  {
    files: ['tools/**/*.mjs', '*.js'],
    languageOptions: {
      globals: {
        process: 'readonly',
        console: 'readonly',
        Buffer: 'readonly',
        setTimeout: 'readonly',
        clearTimeout: 'readonly',
        fetch: 'readonly',
        URL: 'readonly',
      },
    },
  },
);
