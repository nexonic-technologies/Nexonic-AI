# Listening helper

`nexonic-listen` turns what the user says into text **on the Mac**, with Apple's
Speech framework (`requiresOnDeviceRecognition`). The app ships it inside the
bundle (`Contents/Resources/helpers/nexonic-listen`) and starts it only while the
user has the microphone on.

```
scripts/build-helpers.sh                     # builds apps/desktop/src-tauri/helpers/nexonic-listen and nexonic-see
apps/desktop/src-tauri/helpers/nexonic-listen status
apps/desktop/src-tauri/helpers/nexonic-listen listen en_US   # then type "stop" and Enter
```

For `npm run dev`, point the app at the built helper:
`NEXONIC_LISTEN_HELPER=$PWD/apps/desktop/src-tauri/helpers/nexonic-listen npm run dev`.

Output is one JSON object per line: `ready`, `level` (0–1), `partial`, `final`,
`error` (with a `code`), `end`. Input commands: `stop` (finish the phrase),
`cancel`. A closed input ends it.

- Audio is never written to disk and never sent anywhere; only the text comes back.
- Languages macOS can recognise only on Apple's servers are refused (`notOnDevice`).
- The usage descriptions are embedded in the binary (`Info.plist` in `__TEXT,__info_plist`),
  and also in the app's `Info.plist`, because macOS refuses microphone and speech access without them.
- In the app the helper runs only when Microphone is granted in Awareness & System; the
  emergency stop and turning Microphone off end it at once.
