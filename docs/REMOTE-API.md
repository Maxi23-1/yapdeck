# Remote API

The phone page and the Stream Deck plugin talk to Yapdeck through a small HTTP and WebSocket server
inside the app. It is off until the user switches on **Phone remote** in the settings.

- Address: `http://<computer>:<port>`, port `5252` unless the user changed it. All network
  interfaces are served, so `127.0.0.1` works for programs on the same computer. Starting Yapdeck
  with the environment variable `YAPDECK_REMOTE_ADDRESS=127.0.0.1` serves only those.
- Everything is JSON in UTF-8. Request bodies are limited to 16 KB.
- Unknown fields and unknown message types must be ignored: new ones may appear in any version.

## Access key

Every call needs the access key, a random text of 32 letters, digits, `-` and `_`. The app shows
it inside a link and a QR code: `http://192.168.1.20:5252/?key=<key>`. Send it in one of these ways:

| Way | Where |
|---|---|
| Header `X-Yapdeck-Key: <key>` | Any request. Preferred outside a browser. |
| `?key=<key>` in the address | Any request. |
| First message `{"type":"auth","key":"<key>"}` | `/api/live` only, within 5 seconds. Preferred in the page, because it keeps the key out of addresses. |

Only `GET /` works without a key: it returns the page itself, which holds no private data. The page
should read `key` from its address, remember it, and remove it from the address bar.

A user can create a new key at any time. The old one stops working at once and open live
connections are closed with code `4401`.

Other rules:

- Ten wrong keys from one address within a minute block that address for one minute (`429`).
- `Host` must be an IP address, `localhost`, or a name ending in `.local`. This stops web pages from
  reaching the app through a forged domain name.
- A request with an `Origin` header must come from the page the app itself serves. Programs that are
  not browsers normally send no `Origin`, which is fine.

## Errors

Failures have a JSON body: `{"error": {"kind": "notFound", "detail": "..."}}`. `detail` is optional.

| Status | `kind` | Meaning |
|---|---|---|
| 400 | `badRequest` | The body is not what the call expects. |
| 401 | `badKey` | No key, or a wrong one. |
| 403 | `badOrigin` | Refused `Host` or `Origin`. |
| 404 | `notFound` | No such sound, collection, voice or path. |
| 429 | `tooManyTries` | Too many wrong keys. Try again in a minute. |
| 500 | anything else | The app could not do it. |

A body over 16 KB gets a plain `413`.

## Objects

### Sound

| Field | Type | |
|---|---|---|
| `id` | string | |
| `title` | string | |
| `duration` | number | Seconds. |
| `color` | number or null | Palette index 0 to 11. Already resolved: a sound without its own colour gets that of its first collection. |
| `emoji` | string or null | |
| `collections` | string[] | Collection ids. |
| `favorite` | boolean | |
| `mode` | string | `restart`, `toggle`, `overlap`, `hold` or `loop`. Already resolved: never null. |

`mode` tells what pressing the sound does. `hold` plays while the button is down, so send `release`
when it goes up. For every other mode `release` does nothing, so it is safe to send it always.

### Collection

`{ "id": string, "name": string, "color": number, "emoji": string | null }`

### Voice

| Field | Type | |
|---|---|---|
| `id` | string | |
| `name` | string | |
| `category` | string | |
| `color` | string | `#rrggbb` |
| `look` | object | `body`, `eyes`, `mouth` and `top`: names of the parts of the drawn creature. |
| `favorite` | boolean | |

### VoiceState

`{ "on": boolean, "current": string | null, "hearSelf": boolean }`. `current` stays set while effects
are off: it is the voice that would come on.

### Volume

`{ "monitor": number, "mic": number }`, both 0 to 5. `monitor` is how loud sounds are in the user's
headphones, `mic` how loud they are for other people.

### Playing

| Field | Type | |
|---|---|---|
| `id` | number | This playback. The same sound can play several times at once. |
| `sound` | string | Sound id. Previews from the editor use ids that are not in `sounds`. |
| `position` | number | Seconds, at the moment the message was sent. |
| `duration` | number | Seconds. |
| `paused` | boolean | |
| `looping` | boolean | `position` starts over after `duration`. |

### State

```json
{
  "version": "0.1.0",
  "sounds": [Sound],
  "collections": [Collection],
  "voices": [Voice],
  "voice": VoiceState,
  "volume": Volume,
  "playing": [Playing],
  "theme": "dark",
  "accent": 0
}
```

`sounds`, `collections` and `voices` are in the user's own order. `theme` is `dark`, `light` or
`system`; `accent` is a palette index.

## HTTP

`GET /api/state` returns a State.

The calls below are `POST` with a JSON body (`Content-Type: application/json`). They answer
`204 No Content`, before the sound is audible.

| Path | Body | |
|---|---|---|
| `/api/play` | `{"sound": id}` | Presses a sound: starts it, or stops it if its mode says so. |
| `/api/release` | `{"sound": id}` | Lets go of a sound. Only matters for `hold`. |
| `/api/stop` | `{}` or `{"sound": id}` or `{"id": number}` | Stops everything, one sound, or one playback. |
| `/api/random` | `{"collection": id}` or `{"collection": null}` | Plays a random sound from a collection, or from the whole library. |
| `/api/voice` | `{"voice": id}` or `{"voice": null}` | Picks a voice and switches effects on. `null` switches them off. |
| `/api/voice-on` | `{"on": boolean}` or `{}` | Switches effects on or off with the current voice. `{}` flips them. |
| `/api/hear-self` | `{"on": boolean}` or `{}` | Lets you hear your own voice, or stops it. `{}` flips it. |
| `/api/volume` | `{"monitor": number, "mic": number}` | Either field may be left out. Values are limited to 0 to 5. |
| `/api/queue` | `{"sound": id, "next": boolean}` | Adds a sound to the end of the queue, or in front of what comes if `next` is true. It does not start by itself. |
| `/api/collection` | `{"collection": id or name, "shuffle": boolean}` | Plays a whole collection instead of the queue, one sound after another. Without `shuffle` that stays as it was. |
| `/api/next`, `/api/previous` | `{}` | Moves through the queue and plays. |
| `/api/pause` | `{"paused": boolean}` or `{}` | Pauses the queue, or goes on with it. `{}` flips it. |

Example:

```
curl -X POST http://127.0.0.1:5252/api/play \
  -H "X-Yapdeck-Key: $KEY" -H "Content-Type: application/json" -d '{"sound":"k3v9x2ma"}'
```

## Live connection

`ws://<computer>:<port>/api/live`. Every message is one JSON object in a text frame with a `type`.

### From the app

The first message after the key was accepted is always `state`. After that, only what changes:

| `type` | Other fields | When |
|---|---|---|
| `state` | all fields of State | Once, on connecting. Also after a backup is restored. |
| `library` | `sounds`, `collections` | Sounds or collections were added, removed, moved or changed. |
| `voices` | `voices` | The list of voices changed. |
| `voice` | `voice`: VoiceState | |
| `volume` | `volume`: Volume | |
| `playing` | `playing`: Playing[] | Something started, ended, was paused, or jumped. Not sent while time passes: advance `position` yourself. |
| `look` | `theme`, `accent` | |
| `error` | `error`: `{kind, detail?}` | A command on this connection failed, or a sound could not be played. |

### To the app

Every `POST` call also exists as a message, which reacts faster than a new request: use the last
part of the path as `type` and add the same fields.

```json
{"type": "play", "sound": "k3v9x2ma"}
{"type": "release", "sound": "k3v9x2ma"}
{"type": "stop"}
{"type": "random", "collection": null}
{"type": "voice", "voice": "robot"}
{"type": "voice-on"}
{"type": "volume", "mic": 0.8}
```

Sounds in `hold` mode that were pressed through a connection are released when it closes, so a phone
that loses its signal does not leave a sound playing.

The app sends a WebSocket ping every 20 seconds and closes a connection that has been silent for 60.
Browsers answer pings by themselves. When the connection closes, reconnect after 1 second, then 2, 4
and at most 10. Close codes: `4401` wrong or replaced key (ask the user to scan again, do not
retry), `4408` no key within 5 seconds, `1013` too many connections, `1001` the app is closing or
the remote was switched off.

At most 16 connections are served at once.
