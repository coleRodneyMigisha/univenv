# {{name}}

A FastAPI backend. Items can be listed and created. The database is SQLite by default.

## Run it

    cp .env.example .env
    uvicorn app.main:app --reload

Then open http://localhost:8000/docs.

## Test it

    python -m pytest

## Docker

    docker build -t {{package}} .
    docker run -p 8000:8000 {{package}}

Author: {{author}}, {{year}}
