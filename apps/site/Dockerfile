# NovaScreen download page: build with Node, serve the static files with nginx.
# The build context is the REPOSITORY ROOT (Dokploy sends the whole repo), so every
# path below starts with apps/site/. Dockerfile.dockerignore, next to this file,
# keeps everything outside apps/site out of the context.
# Dokploy: Build Path "/", Docker File "apps/site/Dockerfile", Docker Context Path ".",
# container port 80. Locally, from the repo root: docker build -f apps/site/Dockerfile .

FROM node:22-alpine AS build
WORKDIR /app
# Dependencies first, so a change to the page alone reuses this layer.
COPY apps/site/package.json apps/site/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY apps/site/ ./
RUN npm run build

FROM nginx:1.27-alpine
COPY apps/site/nginx.conf /etc/nginx/conf.d/default.conf
COPY --from=build /app/dist /usr/share/nginx/html
EXPOSE 80
HEALTHCHECK --interval=30s --timeout=3s --start-period=5s --retries=3 \
  CMD wget -q --spider http://127.0.0.1/healthz || exit 1
