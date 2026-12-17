# ISK website

Use Node 24.14+ and stable Rust. From `website/`:

```sh
npm ci
npm run dev
# http://localhost:4321/isk/
npm run build
npm run preview
```

The static build runs the local CLI on three examples, checks the preview
against inspected byte spans, runs the shipping decision table, reads the
Parcel records using `tar` and aggregates matched shipping trials from JSONL.
The order demo runs `isk verify`, inspects the two policy functions and
replays the recorded reference edits. Model results are loaded separately.
Every `benchmarks/results/YYYY-MM-DD-name/README.md` is linked in the
research archive on the next build. Add new study-specific visualizations
in `src/data.mjs` and `src/pages/index.astro`; keep denominators and failed
trials visible. Restart
the dev server after changing inputs outside `website/`.

Select **GitHub Actions** in Settings → Pages. Pull requests build only;
pushes to `main` deploy `dist/` at https://deed-ee.github.io/isk/.
