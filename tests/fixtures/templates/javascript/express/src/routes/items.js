// Item endpoints: list items and create one. Items are kept in memory,
// so they are lost when the server restarts. Replace this with a database later.
import express from "express";
import { isNonEmptyString } from "../lib/validate.js";

const router = express.Router();
const items = [];

router.get("/", (req, res) => {
  res.json(items);
});

router.post("/", (req, res) => {
  const name = req.body?.name;
  if (!isNonEmptyString(name)) {
    return res.status(400).json({ error: "name is required" });
  }
  const item = { id: items.length + 1, name };
  items.push(item);
  res.status(201).json(item);
});

export default router;
