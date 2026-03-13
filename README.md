# PoroLens

PoroLens is a Tauri desktop tool for CN LoL client data (Riot Client -> LCU).

## Run (Full Tauri Desktop App)

Run in `lcu-panel`:

```bash
cd lcu-panel
npm run tauri
```

## Run (Frontend Only, Vue Debug)

If you only want to debug the web UI (without Tauri features):

```bash
cd lcu-panel
npm run dev
```

## Build for Testers (Tauri Package)

Run in `lcu-panel`:

```bash
cd lcu-panel
npm install
npm run tauri build
```

Build output will be generated under:
- `lcu-panel/src-tauri/target/release/bundle`
- or subfolders under `lcu-panel/src-tauri/target/`

## Docs

- Frontend/backend API guide: [README.frontend-api.md](./README.frontend-api.md)

