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
against inspected byte spans and reads the Parcel trial records using `tar`. Restart
the dev server after changing inputs outside `website/`.

Select **GitHub Actions** in Settings → Pages. Pull requests build only;
pushes to `main` deploy `dist/` at https://deed-ee.github.io/isk/.
