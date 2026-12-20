FROM python:3.12-slim

WORKDIR /code

# Install the libraries first so Docker can reuse this layer when only code changes.
RUN pip install --no-cache-dir fastapi uvicorn sqlalchemy pydantic python-dotenv

COPY app ./app

EXPOSE 8000
CMD ["uvicorn", "app.main:app", "--host", "0.0.0.0", "--port", "8000"]
