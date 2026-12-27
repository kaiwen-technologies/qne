# @qne/module-sdk

Types for `window.qne`, the interface that Qne gives to every module. There is no code in this package, and a module does not bundle it.

```ts
import type { QneError } from "@qne/module-sdk";

const { language } = await qne.ready;
try {
  await qne.clipboard.writeText("Hello");
} catch (error) {
  if ((error as QneError).code === "inactive") showHint(language);
}
```

`cargo run -p qne-module-cli -- create example.timer my-module` writes a module to start from, and `check` finds common mistakes.

Every permission has to be in the module's manifest. See ADR-0008, ADR-0009 and ADR-0013 in `docs/adr`.

The package is not published. Its version is that of Qne, which `sdkRange` in the manifest is compared with.
