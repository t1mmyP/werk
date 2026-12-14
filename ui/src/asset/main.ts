import { mount } from "svelte";
import "../app.css";
import AssetWindowApp from "./AssetWindowApp.svelte";

export default mount(AssetWindowApp, { target: document.getElementById("app")! });
