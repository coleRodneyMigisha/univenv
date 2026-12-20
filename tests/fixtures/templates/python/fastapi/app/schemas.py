"""Request and response shapes (pydantic). Keep these separate from the database models."""

from pydantic import BaseModel, ConfigDict


class ItemIn(BaseModel):
    """What the client sends when it creates an item."""

    name: str


class ItemOut(BaseModel):
    """What the API sends back for an item."""

    model_config = ConfigDict(from_attributes=True)

    id: int
    name: str
