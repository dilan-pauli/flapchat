# View-once photos over Matrix

An Android app for sending photos that can be seen once. It opens on the camera: take a photo,
write on it, send it to a friend. Once they've looked, it's gone.

It runs on [Matrix](https://matrix.org), so there is no central service behind it. Everyone signs
in to whichever server they like, including your own, with whatever sign-in that server offers.

## Install

Add this repository's address to [Obtainium](https://obtainium.imranr.dev), which installs the
newest release and keeps it up to date. Or download the APK from the releases page. It needs
Android 7 or later on a 64-bit ARM phone.

Friends need the app too. In other Matrix apps, these photos don't show up.

## What to expect

- **Photos are end-to-end encrypted**, always. If a chat with someone isn't encrypted, the app
  starts a new one rather than use it.
- **A photo opens once.** That's recorded before it appears, so closing the app doesn't bring it
  back. Unopened photos are only ever decrypted in memory.
- **Sending can't be lost.** Photos wait on the phone, encrypted, until the server has them.
- **Opening deletes.** The message holding a photo's key is removed from the server, which is also
  how the sender learns it was opened.

And what it can't do:

- **Someone determined can keep a copy**, with a screenshot, a second camera or a modified app.
- **The encrypted file may stay on the server** until the server clears out old media. Without the
  deleted key nobody can read it.
- **No notifications yet.** Photos arrive when you open the app.
- One friend at a time per chat: no groups, videos or stories.

## Signing in

| Your server | What you see |
|---|---|
| Matrix Authentication Service, or any other OAuth server | Its own sign-in page, and account creation if it's allowed |
| Its own single sign-on | A button for each provider |
| Passwords | Username and password |

If an OAuth server only accepts apps it knows, the app asks for a client ID. Register it as a
public native client whose redirect address is the one described under *Your own build*.

## Your own build

The app's name, ID and website aren't in the source. Set them as repository variables under
Settings → Secrets and variables → Actions, and every build uses them:

| Variable | Example | |
|---|---|---|
| `APP_NAME` | `View Once` | Shown under the icon |
| `APP_WEBSITE` | `https://viewonce.example` | Shown by servers when signing in |
| `APP_ID` | `example.viewonce.client` | Must start with the website's address, reversed |

The redirect address for signing in is the app ID's scheme followed by `:/oauth`, so
`example.viewonce.client:/oauth` here. To build on a computer instead, copy
`app.example.properties` to `app.local.properties` and edit that.

**Use your own signing key** before relying on the app. Until then builds are signed with a key
that's in this repository, and anyone could make an update your phone would accept:

```sh
keytool -genkeypair -keystore signing.keystore -alias app -keyalg RSA -keysize 4096 -validity 10000
base64 -w0 signing.keystore
```

Add three secrets in the same place: `SIGNING_KEYSTORE` (the output of the last command),
`SIGNING_ALIAS` (`app`) and `SIGNING_PASSWORD`. Keep the file safe, because updates need the same
key forever.

Changing the app ID or the key makes a different app as far as Android is concerned. Set up your
recovery key in the app's settings first, uninstall, then install the new one.

Raising the version in `src-tauri/tauri.conf.json` publishes a release, once the checks pass.

## Working on it

```
crates/snap-core/          Accounts, friends and photos over Matrix. Knows nothing about screens.
plugins/native-camera/     The camera, underneath a see-through web page
plugins/native-platform/   Secure storage, the browser round trip, sharing
src-tauri/                 Joins the three together
src/                       The interface
```

```sh
npm ci
npm run dev                   # the interface in a browser, with a pretend account (add ?new for first launch)
npm run test:e2e              # the interface's tests
scripts/test_server.sh &      # a throwaway Matrix server
cargo test -p snap-core -- --include-ignored
npx tauri android build --apk --target aarch64
```

With only one phone, the stand-in friend accepts everyone and sends each photo straight back:

```sh
FRIEND_PASSWORD=… cargo run -p snap-core --example friend -- example.org robin
```
