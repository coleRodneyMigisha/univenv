"""The FastAPI app. Run with: uvicorn app.main:app --reload"""

from dotenv import load_dotenv

# Copy values from .env into the environment. This must run before app.settings is read.
load_dotenv()

from fastapi import FastAPI  # noqa: E402
from fastapi.middleware.cors import CORSMiddleware  # noqa: E402

from app import models  # noqa: E402  (importing registers the tables)
from app.db import Base, engine  # noqa: E402
from app.routers import items  # noqa: E402
from app.settings import settings  # noqa: E402

# Create any missing tables when the app starts. Fine for a starter, use migrations later.
Base.metadata.create_all(bind=engine)

app = FastAPI(title="{{name}}")
app.add_middleware(
    CORSMiddleware,
    allow_origins=settings.cors_origins,
    allow_methods=["*"],
    allow_headers=["*"],
)
app.include_router(items.router)


@app.get("/health")
def health() -> dict:
    """Simple check that the server is up."""
    return {"status": "ok"}
