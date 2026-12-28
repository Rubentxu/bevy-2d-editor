module.exports = {
  root: true,
  env: {
    browser: true,
    es2022: true,
  },
  extends: [
    "eslint:recommended",
    "plugin:@typescript-eslint/recommended",
    "plugin:react/recommended",
    "plugin:react-hooks/recommended",
  ],
  parser: "@typescript-eslint/parser",
  parserOptions: {
    ecmaVersion: "latest",
    sourceType: "module",
    ecmaFeatures: {
      jsx: true,
    },
  },
  plugins: ["@typescript-eslint", "react", "react-hooks"],
  settings: {
    react: {
      version: "detect",
    },
  },
  rules: {
    // React 17+ automatic JSX transform: the global React import is no
    // longer required, so this rule is obsolete (not a debt waiver).
    "react/react-in-jsx-scope": "off",
    // TASK-736: the formerly disabled quality rules are active as errors.
    // Existing violations are baselined per file/rule by
    // tools/archcheck/eslint-ratchet.mjs (npm run lint), which forbids new
    // debt and counts inline disable directives too (no indiscriminate any).
    "react/no-unescaped-entities": "error",
    "react-hooks/exhaustive-deps": "error",
    "@typescript-eslint/no-explicit-any": "error",
    "@typescript-eslint/no-unused-vars": "error",
  },
  overrides: [
    {
      files: ["tests/**/*.{ts,tsx}", "**/*.{test,spec}.{ts,tsx}"],
      rules: {
        "no-console": "off",
      },
    },
  ],
};
