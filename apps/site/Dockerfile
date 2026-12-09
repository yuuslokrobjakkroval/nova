# NovaScreen download page: build with Node, serve the static files with nginx.
# Build context is this folder (apps/site). In Dokploy: Build Type "Dockerfile",
# Dockerfile Path "apps/site/Dockerfile", Docker Context Path "apps/site", container port 80.

FROM node:22-alpine AS build
WORKDIR /app
# Dependencies first, so a change to the page alone reuses this layer.
COPY package.json package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY . .
RUN npm run build

FROM nginx:1.27-alpine
COPY nginx.conf /etc/nginx/conf.d/default.conf
COPY --from=build /app/dist /usr/share/nginx/html
EXPOSE 80
HEALTHCHECK --interval=30s --timeout=3s --start-period=5s --retries=3 \
  CMD wget -q --spider http://127.0.0.1/healthz || exit 1
