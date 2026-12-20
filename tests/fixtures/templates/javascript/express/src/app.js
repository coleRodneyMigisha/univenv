// The Express app: middleware, the health check and the routes.
import express from "express";
import cors from "cors";
import itemRoutes from "./routes/items.js";

const app = express();

// Read the allowed frontend addresses from CORS_ORIGINS (comma-separated).
const origins = (process.env.CORS_ORIGINS || "http://localhost:5173")
  .split(",")
  .map((o) => o.trim())
  .filter(Boolean);

app.use(cors({ origin: origins }));
app.use(express.json());

app.get("/health", (req, res) => {
  res.json({ status: "ok" });
});

app.use("/items", itemRoutes);

export default app;
