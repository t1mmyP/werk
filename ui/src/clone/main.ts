import { mount } from "svelte";
import "../app.css";
import CloneApp from "./CloneApp.svelte";

export default mount(CloneApp, { target: document.getElementById("app")! });
