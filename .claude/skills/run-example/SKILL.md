---
name: run-example
description: Start FINN and its browser example page, then open the page. Use when the user asks to run, launch, start or stop the example or demo.
---

# Run the browser example

Run everything from the repository root.

1. Check for copies that are already running:

   ```sh
   lsof -nP -iTCP:7346 -iTCP:8000 -sTCP:LISTEN
   ```

   - `finn` on 7346: reuse it and skip step 3. Tell the user it may be an older build.
   - Port 8000 in use: if `curl -s http://localhost:8000` returns the page titled
     "FINN browser example", reuse it and skip step 4. Otherwise serve on another
     free port and use that port below.
   - Anything else on 7346: stop and tell the user. The page is hardcoded to that port.
   - Never kill a process you did not start.

2. Build in the foreground, so compile errors are visible: `cargo build`

3. Start FINN as a background task (`run_in_background`): `./target/debug/finn`

4. Start the page server as a second background task:

   ```sh
   python3 -m http.server 8000 -b 127.0.0.1 -d examples/browser
   ```

5. Confirm both are up before opening the page, because it does not reconnect:

   ```sh
   curl -s --retry 10 --retry-delay 1 --retry-connrefused -o /dev/null -w '%{http_code}\n' http://127.0.0.1:7346/ws
   curl -s --retry 10 --retry-delay 1 --retry-connrefused -o /dev/null -w '%{http_code}\n' http://localhost:8000/
   ```

   Expect `400` from FINN (it is up, and this is not a WebSocket request) and `200`
   from the page. Otherwise read the background task's output and report the error.

6. Open the page: `open http://localhost:8000` (`xdg-open` on Linux, `start` on Windows).

7. Tell the user to click **system.ping** and answer the FINN dialog. Leave the
   dialog to them: consent is theirs to give. Mention that a denial lasts until
   FINN restarts, and that they can ask you to stop the example.

## Stopping

Stop only the background tasks started here, using their task IDs.
