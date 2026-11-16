# Pictures of the user manual

The pictures in this folder belong to [USER-MANUAL.html](../USER-MANUAL.html). They are screenshots of the
built browser app with its invented sample factory, taken by a headless Chrome or Edge:

```sh
npm run build:static -w @beta/marker-web
node marker/deploy/manual-shots.mjs marker/out/static-app
```

Take them again whenever a screen in the manual changes. The website copies this folder next to the manual, and the
app shows the same pictures in Help (they are part of the app's offline copy).
