// Starts the web server. The Express app itself is defined in app.js.
import app from "./app.js";

const port = Number(process.env.PORT) || 3000;

app.listen(port, () => {
  console.log(`{{name}} listening on http://localhost:${port}`);
});
