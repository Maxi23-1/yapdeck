import "@fontsource-variable/onest";
import { mount } from "svelte";
import "./app.css";
import App from "./App.svelte";
import { start } from "./lib/state.svelte";

const target = document.getElementById("app")!;
start().then(() => mount(App, { target }));
