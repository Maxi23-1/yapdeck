import { mount } from "svelte";
import "./fonts.css";
import "./app.css";
import App from "./App.svelte";
import { settle } from "./lib/rest";
import { app, start } from "./lib/state.svelte";
import { mark, report } from "./lib/timing";

mark("page script");
const target = document.getElementById("app")!;
start().then(() => {
  mark("answer from the engine");
  mount(App, { target });
  settle();
  if (app.timing) report();
});
