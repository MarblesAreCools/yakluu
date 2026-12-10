import { mount } from "svelte";
import WebApp from "./WebApp.svelte";
import "../app.css";

// Shows pushes while YaKluu is closed, and lets it start without a connection.
navigator.serviceWorker?.register("./sw.js").catch(() => {});

export default mount(WebApp, { target: document.getElementById("app")! });
