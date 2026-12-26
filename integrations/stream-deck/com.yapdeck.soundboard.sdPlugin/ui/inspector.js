"use strict";
// The settings panel for every action. The plugin side is src/inspector.ts.

const STATUS = {
  unpaired: "Not connected",
  connecting: "Connecting…",
  connected: "Connected",
  offline: "Yapdeck is not running",
  badKey: "The link no longer works",
};
const HINTS = {
  unpaired: "In Yapdeck, open Settings, then Phone and Stream Deck. Switch it on, copy the link and paste it here.",
  badKey: "Yapdeck has a new link. Copy it from Settings, Phone and Stream Deck, and paste it here.",
  badLink: "That is not a Yapdeck link. It looks like the example below.",
};

const $ = (id) => document.getElementById(id);
const el = (tag, className = "", ...children) => {
  const node = document.createElement(tag);
  if (className) node.className = className;
  node.append(...children);
  return node;
};
const plain = (text) => text.toLowerCase().normalize("NFD").replace(/\p{M}/gu, "");

let socket;
let panel;
let action;
let settings = {};
let lists = { sounds: [], collections: [], voices: [], palette: [] };
let status = "connecting";
let isChanging = false;
let redraw = () => {};

const send = (event, payload, context = panel) => socket.send(JSON.stringify({ event, action, context, payload }));

function save(change) {
  settings = { ...settings, ...change };
  send("setSettings", settings);
}

function row(label, ...content) {
  return el("div", "row", el("span", "label", label), ...content);
}

function choice(options, current, choose) {
  const box = el("div", "choice");
  for (const [value, name] of options) {
    const button = el("button", "", name);
    button.setAttribute("aria-pressed", value === current);
    button.onclick = () => {
      for (const other of box.children) other.setAttribute("aria-pressed", other === button);
      choose(value);
    };
    box.append(button);
  }
  return box;
}

/** A list with a search field. `items` is called again whenever the app's lists change. */
function picker(placeholder, nothing, items, current, choose) {
  const search = el("input");
  search.type = "text";
  search.placeholder = placeholder;
  search.spellcheck = false;
  const list = el("div", "list");
  const fill = () => {
    const words = plain(search.value).split(/\s+/).filter(Boolean);
    const all = items();
    const found = all.filter((item) => words.every((word) => plain(`${item.title} ${item.note ?? ""}`).includes(word)));
    const at = list.scrollTop;
    list.replaceChildren(
      ...found.map((item) => {
        const mark = el("span", "mark", item.emoji ?? "");
        if (item.color) mark.style.setProperty("--color", item.color);
        const button = el("button", "", mark, el("span", "", item.title));
        if (item.note) button.append(el("small", "", item.note));
        button.setAttribute("aria-pressed", item.id === current());
        button.onclick = () => {
          choose(item);
          for (const other of list.children) other.setAttribute("aria-pressed", other === button);
        };
        return button;
      }),
    );
    if (!found.length) list.append(el("p", "", all.length ? "Nothing with that name." : nothing()));
    list.scrollTop = at;
  };
  search.oninput = () => {
    fill();
    list.scrollTop = 0;
  };
  fill();
  redraw = fill;
  const box = el("div", "picker", search, list);
  requestAnimationFrame(() => list.querySelector('[aria-pressed="true"]')?.scrollIntoView({ block: "center" }));
  return box;
}

const emptyText = (text) => () => (status === "connected" ? text : "Connect to Yapdeck to see your list.");
const tall = (node) => {
  node.classList.add("top");
  return node;
};

const PANELS = {
  play(fields) {
    const isRandom = settings.source === "random";
    const paint = (item) => ({ ...item, color: lists.palette[item.color] });
    fields.append(
      row("Plays", choice([["sound", "One sound"], ["random", "A random sound"]], isRandom ? "random" : "sound", (source) => {
        settings.source = source;
        // Until something is picked in the new list, the key stays as it was.
        if (source === "random" || settings.sound) save({});
        draw();
      })),
    );
    const remember = ({ title, emoji, color }) => ({ title, emoji: emoji ?? null, color });
    fields.append(
      tall(
        isRandom
          ? row("From", picker(
              "Search collections",
              emptyText("You have no collections yet."),
              () => [{ id: null, title: "All sounds" }, ...lists.collections.map(paint)],
              () => settings.collection ?? null,
              ({ id }) => save({ collection: id, ...remember(lists.collections.find((item) => item.id === id) ?? { title: "Random sound" }) }),
            ))
          : row("Sound", picker(
              "Search your sounds",
              emptyText("Your deck is empty. Add sounds in Yapdeck."),
              () => lists.sounds.map(paint),
              () => settings.sound,
              ({ id }) => save({ source: "sound", sound: id, ...remember(lists.sounds.find((item) => item.id === id)) }),
            )),
      ),
    );
  },
  voice(fields) {
    fields.append(
      tall(row("Voice", picker(
        "Search voices",
        emptyText("There are no voices."),
        () => lists.voices.map((voice) => ({ ...voice, note: voice.category })),
        () => settings.voice,
        ({ id }) => {
          const { title, color, look } = lists.voices.find((voice) => voice.id === id);
          save({ voice: id, name: title, color, look });
        },
      ))),
    );
  },
  volume(fields, isDial) {
    fields.append(row("Of sounds", choice([["monitor", "For me"], ["mic", "For others"]], settings.target ?? "monitor", (target) => save({ target }))));
    if (!isDial) {
      fields.append(row("Press to", choice([["up", "Turn up"], ["down", "Turn down"]], settings.direction ?? "up", (direction) => save({ direction }))));
    }
    const step = el("select");
    for (const size of [1, 2, 5, 10, 20]) step.append(new Option(`${size}%`, size));
    step.value = settings.step ?? 5;
    step.onchange = () => save({ step: Number(step.value) });
    fields.append(row("Step", step));
  },
};

let isDial = false;
function draw() {
  redraw = () => {};
  $("fields").replaceChildren();
  PANELS[action.split(".").pop()]?.($("fields"), isDial);
}

function showStatus(hint = HINTS[status]) {
  const needsLink = isChanging || status === "unpaired" || status === "badKey";
  $("status").textContent = STATUS[status];
  $("light").className = `light ${status}`;
  $("change").hidden = needsLink;
  $("pair").hidden = !needsLink;
  $("hint").textContent = hint ?? HINTS.unpaired;
}

$("change").onclick = () => {
  isChanging = true;
  showStatus();
  $("link").focus();
};
$("pair").onsubmit = (event) => {
  event.preventDefault();
  if ($("link").value.trim()) send("sendToPlugin", { type: "pair", link: $("link").value });
};

function receive(message) {
  if (message.type === "status") {
    // The link goes away as soon as it has done its job.
    if (message.status === "connected") {
      isChanging = false;
      $("link").value = "";
    }
    status = message.status;
    showStatus();
    redraw();
  } else if (message.type === "lists") {
    lists = message;
    redraw();
  } else if (message.type === "badLink") {
    showStatus(HINTS.badLink);
  }
}

/** Called by the Stream Deck app once the panel has loaded. */
window.connectElgatoStreamDeckSocket = (port, uuid, registerEvent, _info, actionInfo) => {
  const info = JSON.parse(actionInfo);
  panel = uuid;
  action = info.action;
  settings = info.payload.settings;
  isDial = info.payload.controller === "Encoder";
  draw();
  socket = new WebSocket(`ws://127.0.0.1:${port}`);
  socket.onopen = () => {
    socket.send(JSON.stringify({ event: registerEvent, uuid }));
    send("sendToPlugin", { type: "hello" });
  };
  socket.onmessage = ({ data }) => {
    const { event, payload } = JSON.parse(data);
    if (event === "sendToPropertyInspector") receive(payload);
    if (event === "didReceiveSettings") settings = payload.settings;
  };
};
