# p∞ng — development and Docker commands
# Run `make` or `make help` to list available targets.

.DEFAULT_GOAL := help

IMAGE       ?= poong
PORT        ?= 8197
RUST_LOG    ?= poong=info
CARGO       ?= cargo

.PHONY: help build run test clippy fmt fmt-check clean \
        docker-build docker-run up down logs restart shell

help: ## Show this help
	@grep -E '^[a-zA-Z0-9_.-]+:.*##' $(MAKEFILE_LIST) | sort | \
		awk 'BEGIN {FS = ":.*## "}; {printf "  \033[36m%-16s\033[0m %s\n", $$1, $$2}'

build: ## Build release binary locally (target/release/poong)
	$(CARGO) build --release --locked

run: ## Run the server locally with cargo
	$(CARGO) run

test: ## Run the test suite
	$(CARGO) test --locked

clippy: ## Run the Clippy linter
	$(CARGO) clippy --locked -- -D warnings

fmt: ## Format Rust source with rustfmt
	$(CARGO) fmt

fmt-check: ## Check formatting without writing changes
	$(CARGO) fmt --check

clean: ## Remove local build artifacts and the Docker image
	$(CARGO) clean
	-docker rmi $(IMAGE) 2>/dev/null || true

docker-build: ## Build the Docker image (tag: $(IMAGE))
	docker build -t $(IMAGE) .

docker-run: docker-build ## Build and run a one-off container (http://localhost:$(PORT))
	docker run --rm -p $(PORT):8197 -e RUST_LOG=$(RUST_LOG) $(IMAGE)

up: ## Start the server in the background via Docker Compose
	PORT=$(PORT) RUST_LOG=$(RUST_LOG) docker compose up --build -d

down: ## Stop and remove Docker Compose services
	docker compose down

logs: ## Follow Docker Compose logs
	docker compose logs -f

restart: down up ## Rebuild and restart Docker Compose services

shell: ## Open a shell inside the running Compose container
	docker compose exec poong sh
