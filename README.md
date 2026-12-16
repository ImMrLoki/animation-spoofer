# Animation Spoofer

[![Support updates on Ko-fi](https://img.shields.io/badge/Ko--fi-support%20updates-FF5E5B?logo=ko-fi&logoColor=white)](https://ko-fi.com/immrloki)

A free, open-source Roblox **animation spoofer**: a Windows app plus a Roblox Studio plugin.

The plugin finds the animation ids in your place. The app downloads each animation and uploads a copy to **your** account or group. Then the plugin swaps the new ids into your Animation objects and scripts, as one change you can undo.

## Support

Animation Spoofer is free and always will be. If it saved you time and you want to help keep it updated, you can support it on **[Ko-fi](https://ko-fi.com/immrloki)**. Entirely optional: every feature stays free either way.

## What's in a release

| File | What it is |
|---|---|
| `AnimationSpoofer.exe` | The desktop app. Keep its window open while you spoof. |
| `AnimationSpoofer.rbxm` | The Studio plugin. |
| `AnimationSpoofer-source.zip` | The full source code of this release. |
| `LICENSE` | GNU GPL v3.0. |
| `SHA256SUMS.txt` | Checksums for the files above. |

## Install

1. Put `AnimationSpoofer.rbxm` in your Studio plugins folder: `%LOCALAPPDATA%\Roblox\Plugins`. In Studio, Plugins tab > **Plugins Folder** opens it. Restart Studio.
2. Put `AnimationSpoofer.exe` anywhere and run it. A console window opens, and the settings page opens in your browser.
   - Windows SmartScreen may warn because the exe isn't code-signed. Choose **More info > Run anyway**, or build it yourself (see [Build from source](#build-from-source)).
3. Make an Open Cloud API key (next section) and paste it into **Open Cloud API key > Save**.

## Make an Open Cloud API key

1. Go to <https://create.roblox.com/dashboard/credentials> > **API Keys** > **Create API Key**.
   - To upload to a **group**, switch to that group at the top of the Creator Dashboard first, so the key belongs to the group.
2. Under **Access Permissions**, add these API systems:

   | API system | Operations | Scope | Used for |
   |---|---|---|---|
   | **assets** | Read, Write | `asset:read`, `asset:write` | Uploading the copies, checking the upload |
   | **legacy-asset** | Manage | `legacy-asset:manage` | Downloading the originals through Open Cloud asset delivery |

3. Under **Security**, add your IP address (or `0.0.0.0/0` to allow any IP). Set an expiry date if you want one.
4. Click **Save & Generate Key**, copy the key, and paste it into the app.

The app shows the key's owner and its permissions after you save it, and warns if one is missing.

## Use

1. Run `AnimationSpoofer.exe` and keep its window open.
2. In Studio, open your place and click **Animation Spoofer** in the Plugins tab.
3. The first time, Studio asks whether the plugin may make HTTP requests to `127.0.0.1`. Allow it. That's how it talks to the app on your own PC.
4. **App:** click **Check app**. It should say *Ready*.
5. **1. Scan:** click **Scan this place** to do everything, or select one or a few things in the Explorer (an Animation, a model, a folder, a script; Ctrl+click for several) and click **Scan selected** to do only those and what's inside them. Spoof then works on just what that scan found. The plugin looks in:
   - every `Animation` object's `AnimationId`;
   - the source of every Script, LocalScript and ModuleScript: `rbxassetid://…` and `roblox.com/asset/?id=…` ids, plus plain 7-19 digit numbers if *Plain numbers in scripts* is set to *included*.

   Ids in scripts can also be sounds or images. The app checks each id and skips anything that isn't an animation, and anything you already own.
6. **2. Upload to:** choose *My account* or *Group* (enter the group id).
   **Place id:** Roblox only lets an animation be downloaded in the context of an experience that may use it. Enter a place id from the experience the original animations come from. Leave it empty to use the current place. The app also tries the original creator's public experiences, like Asset-Reuploader does.
7. **3. Spoof:** click **Spoof**. You'll see progress, then one line per id: uploaded (old -> new), skipped, or failed with Roblox's own error message.
8. The new ids are swapped into your Animation objects and scripts in one change history step, so **Ctrl+Z** undoes it. The **Undo last spoof** button does the same, and it leaves alone anything you edited by hand after the spoof.
9. The **id map** (old -> new) is shown in the plugin (click it, then Ctrl+A, Ctrl+C) and on the app's settings page (**Copy id map (JSON)**).

### Optional: the .ROBLOSECURITY cookie

You can ignore this unless downloads fail with the API key.

Some animations can only be downloaded with a logged-in session plus a place id from the experience that may use them. For those, the settings page has an optional cookie field. The cookie gives full access to your account, so:

- only paste it into this app's settings page, never anywhere else;
- remove it (**Remove** button) when you're done;
- the app stores it in Windows Credential Manager, sends it only to `*.roblox.com`, and only uses it when the API key didn't work for that step.

When both are saved, the app tries downloads with the key first, then the cookie, and always uploads with the key.

## Safety

Everything below can be checked in the source.

**Where your key and cookie are stored:** in Windows Credential Manager, entries `AnimationSpoofer:api-key` and `AnimationSpoofer:cookie` (Control Panel > Credential Manager > Windows Credentials). Nothing secret is written next to the exe. Settings without secrets (port, uploads per minute) are in `%APPDATA%\AnimationSpoofer\config.json`.

**Where they are sent:** only to `https://*.roblox.com`. Every request that carries them goes through one function (`Client::send_once` in `app/src/roblox.rs`). It refuses any other host, checked by `app/src/urlguard.rs`, and never follows redirects. Animation files are downloaded from Roblox's CDN (`*.rbxcdn.com`) with no credentials attached.

**Never sent:** the key and cookie are never sent to the Studio plugin or written to logs, and error messages are scrubbed of them before they're shown. There is no telemetry, no update checker and no third-party server.

**The full list of hosts the app contacts:**

| Host | Why | Credentials |
|---|---|---|
| `apis.roblox.com` | Upload (Assets API), check the upload, download through Open Cloud asset delivery, read the key's owner | API key (cookie only if you saved one and use the cookie path) |
| `assetdelivery.roblox.com` | Cookie fallback download | Cookie, only if saved |
| `users.roblox.com` | Who the cookie belongs to | Cookie, only if saved |
| `economy.roblox.com` | Public asset details: name, type, creator | None |
| `games.roblox.com` | The creator's public experiences, as extra place ids to try | None |
| `*.rbxcdn.com` | The animation file itself | None |

**The local server:**
- listens on `127.0.0.1` only (default port 38074), so other machines can't reach it;
- refuses requests whose `Host` isn't `127.0.0.1:<port>` or `localhost:<port>` (blocks DNS rebinding);
- **plugin routes** (`/plugin/*`) refuse any request with an `Origin` header (Studio sends none, browsers always do), require the `X-AnimationSpoofer: plugin` header, and never send CORS headers, so a web page can't drive the app;
- the **settings page** needs a random token that changes every run (it's in the link the app opens), and the page's API also refuses other origins.

**Build it yourself** if you'd rather not trust a downloaded exe. Compare against `SHA256SUMS.txt` if you're checking a release.

## Build from source

You need:
- [Rust](https://rustup.rs) with the MSVC toolchain (Visual Studio Build Tools, "Desktop development with C++");
- [Rokit](https://github.com/rojo-rbx/rokit), which installs Rojo and Lune from `rokit.toml` (`rokit install`).

```powershell
powershell -ExecutionPolicy Bypass -File .\build.ps1             # runs all tests, then builds dist\
powershell -ExecutionPolicy Bypass -File .\build.ps1 -SkipTests  # build only
```

Output goes to `dist\`: the exe, the `.rbxm`, a source zip made from the current commit, LICENSE, README and SHA256SUMS.

### Tests

```powershell
cargo test --manifest-path app/Cargo.toml   # app: 24 tests
lune run plugin/tests/run                   # plugin: 16 tests
```

- **App tests** start the real local server and a mock Roblox on `127.0.0.1`. They cover:
  - the security checks: Host, Origin, plugin header, session token, no CORS;
  - that secrets never appear in responses;
  - full spoof runs with the API key, with the cookie fallback (including the CSRF token round-trip), to a group, and with cookie only;
  - 429 waits, skipping non-animations and already-owned assets, and trying places in order;
  - that the CDN and public lookups never receive credentials;
  - the host allow-list (look-alike domains, `user@host` tricks);
  - a Credential Manager round-trip on a throwaway entry.
- **Plugin tests** run the id scanner and replacer on plain strings, then on real Roblox instances (Lune's roblox library) with fake ChangeHistoryService calls:
  - scan, apply, and undo;
  - undo leaves later hand edits alone;
  - deleted instances are skipped;
  - every plugin file compiles.

No test talks to the real Roblox.

## Troubleshooting

| Message | What to do |
|---|---|
| *Can't reach the Animation Spoofer app* | Start `AnimationSpoofer.exe`. If you changed the port, set the same port in the plugin's App section. |
| *Studio blocked the request* | Allow the plugin's HTTP access: Plugins tab > Manage Plugins > Animation Spoofer. |
| *asset delivery … not authorized for this place* | Enter a place id from the experience the animation is used in. If it still fails, the animation may need the cookie fallback. Or it simply isn't shared with anyone but its owner. |
| *upload failed: … (HTTP 401/403)* | The key is missing **assets: Write**, your IP isn't allowed on the key, or (for groups) the key isn't the group's key. |
| *Couldn't read your user id from the API key* | Enter your user id under **Settings > My user id**. |
| Upload is slow | The app paces uploads (60 a minute by default) and waits out Roblox's rate limits (HTTP 429) on its own. |

## Credits and licence

- Based on **[Asset-Reuploader](https://github.com/kartFr/Asset-Reuploader) by kartFr** (GPL-3.0). This app reuses its animation flow in Rust: asset delivery with a `Roblox-Place-Id`, trying the creator's experiences, the upload rate limiter, and retrying moderated names with a plain one. It also carries over the later fixes: Assets API uploads in place of the removed `ide/publish/UploadNewAnimation`, Open Cloud API key support, and waiting out 429s.
- Licensed under the **GNU General Public License v3.0** (see `LICENSE`). You may share and change it. If you distribute it, changed or not, you must give people the source under the same licence and keep these credits.

## Repo layout

```
app/                 desktop app (Rust)
  src/main.rs        start-up, console, opens the settings page
  src/server.rs      local HTTP server: plugin + settings page routes and checks
  src/roblox.rs      Roblox client: download, upload, rate limits, CSRF, redaction
  src/urlguard.rs    which hosts may receive credentials
  src/jobs.rs        a spoof job: per-id pipeline, worker threads, limiter
  src/secrets.rs     Windows Credential Manager storage
  src/config.rs      non-secret settings
  src/ui.html        the settings page (embedded in the exe)
  src/tests.rs       end-to-end tests against a mock Roblox
plugin/              Studio plugin (Luau, built with Rojo)
  src/init.server.luau  the dock widget and its behaviour
  src/Core/Ids.luau     find/replace ids in text (pure)
  src/Core/Scanner.luau collect ids from a place
  src/Core/Applier.luau put new ids in place; undo
  src/Net.luau          requests to the app
  src/Ui.luau           Studio-themed UI kit
  tests/                Lune tests
build.ps1            tests + builds dist\
```
