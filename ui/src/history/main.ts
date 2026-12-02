import { mount } from "svelte";
import "../app.css";
import FileHistoryApp from "./FileHistoryApp.svelte";

export default mount(FileHistoryApp, { target: document.getElementById("app")! });
