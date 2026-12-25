import js from "@eslint/js";
import stylistic from "@stylistic/eslint-plugin";
import { defineConfig, globalIgnores } from "eslint/config";
import vue from "eslint-plugin-vue";
import globals from "globals";
import ts from "typescript-eslint";

// Keep early exits next to the action they finish inside a guard.
const guard = {
  selector: "IfStatement[alternate=null]:matches([consequent.type=/^(Return|Throw)Statement$/], [consequent.body.0.type=/^(Return|Throw)Statement$/])",
};
const valueReturn = { selector: "ReturnStatement[argument!=null]" };

export default defineConfig(
  globalIgnores([".local/", "artifacts/", "dist/", "src-tauri/target/", "src-tauri/gen/", "src-tauri/runtime/"]),
  {
    files: ["**/*.{js,mjs,cjs,ts,vue}"],
    extends: [js.configs.recommended],
    plugins: { "@stylistic": stylistic },
    rules: {
      "@stylistic/no-multiple-empty-lines": ["error", { max: 1, maxBOF: 0, maxEOF: 0 }],
      "@stylistic/padding-line-between-statements": [
        "error",
        { blankLine: "always", prev: guard, next: "if" },
        { blankLine: "always", prev: "*", next: valueReturn },
      ],
    },
  },
  {
    files: ["**/*.{ts,vue}"],
    extends: [ts.configs.recommended],
  },
  {
    files: ["**/*.vue"],
    extends: [vue.configs["flat/essential"]],
    languageOptions: { parserOptions: { parser: ts.parser } },
  },
  {
    files: ["prototypes/fullscreen-overlay/Icon.vue"],
    rules: { "vue/multi-word-component-names": ["error", { ignores: ["Icon"] }] },
  },
  {
    files: ["src/**/*.{js,ts,vue}", "prototypes/**/*.{js,ts,vue}"],
    languageOptions: { globals: globals.browser },
  },
  {
    files: ["scripts/**/*.{js,mjs,cjs}", "*.config.{js,ts}", "**/vite.config.ts"],
    languageOptions: { globals: globals.node },
  },
);
