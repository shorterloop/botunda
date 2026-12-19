import { defineConfig } from "vite";
import { gzipSync } from "node:zlib";
import { createHash } from "node:crypto";
import { appendFileSync, readFileSync, writeFileSync } from "node:fs";

export default defineConfig({
  base: "/ui/",
  build: {
    license: { fileName: "licenses.md" },
    assetsInlineLimit: 0,
    rollupOptions: {
      onwarn(w, warn) {
        if (w.code !== "MODULE_LEVEL_DIRECTIVE") warn(w);
      },
      input: "src/main.tsx",
      output: {
        inlineDynamicImports: true,
        entryFileNames: "app.js",
        assetFileNames: (asset) =>
          asset.names[0]?.endsWith(".woff2") ? "figtree.woff2" : "app.[ext]",
      },
    },
  },
  plugins: [
    {
      name: "precompress",
      writeBundle() {
        appendFileSync(
          "dist/licenses.md",
          "\n## Figtree\n" +
            readFileSync(
              "node_modules/@fontsource-variable/figtree/LICENSE",
              "utf8",
            ),
        );
        const hash = createHash("sha256");
        for (const name of ["app.js", "app.css"]) {
          const file = "dist/" + name;
          const data = readFileSync(file);
          hash.update(data);
          writeFileSync(file + ".gz", gzipSync(data, { level: 9 }));
        }
        writeFileSync("dist/version", hash.digest("hex").slice(0, 16));
      },
    },
  ],
});
