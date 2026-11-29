import { mount } from "svelte";
import "../app.css";
import "./settings.css";
import SettingsApp from "./SettingsApp.svelte";

export default mount(SettingsApp, { target: document.getElementById("app")! });
