# {{name}}

A full-stack web app. The API is in `backend/` (FastAPI) and the web page is in `frontend/` (React with Vite).

## Run both

Backend, in one terminal:

    cd backend
    cp .env.example .env
    .venv/bin/uvicorn app.main:app --reload

Frontend, in another terminal:

    cd frontend
    cp .env.example .env
    pnpm dev

The page talks to the API at the address in `frontend/.env` (`VITE_API_URL`).

## Test both

    cd backend && python -m pytest
    cd frontend && pnpm test

## Deploy

`render.yaml` describes two services on Render: the backend as a web service and the frontend as a static site.

Author: {{author}}, {{year}}
