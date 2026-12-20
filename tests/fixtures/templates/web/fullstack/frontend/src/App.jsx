// The main screen. Replace this with your own UI.
import { useState } from "react";
import { formatTitle } from "./lib/format.js";

const APP_NAME = "{{name}}";

export default function App() {
  const [text, setText] = useState("");

  return (
    <main>
      <h1>{formatTitle(APP_NAME)}</h1>
      <input
        value={text}
        onChange={(e) => setText(e.target.value)}
        placeholder="Type something"
      />
      <p>{formatTitle(text)}</p>
    </main>
  );
}
