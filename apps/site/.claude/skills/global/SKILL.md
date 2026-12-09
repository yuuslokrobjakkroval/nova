---
name: dashboard-page
description: The layout every Peachy dashboard page follows (header, upgrade banner, stat row, section cards, empty states) and the shared components that build it. Use whenever creating, redesigning or restyling a dashboard page or feature page under src/views/pages/ (feature pages, Media Library, Custom Branding, Activity, Clans, Premium, profile, owner pages), or when the user asks to make a page "follow our structure" or look like Auto Create Roles.
---

# Dashboard page structure

Every dashboard page uses the same layout, modelled on **Auto Create Roles**
(`src/views/pages/feature/auto-roles.tsx`). The building blocks live in
`src/components/dashboard/feature-page.tsx`. Use them instead of hand-writing the markup, so a
style change happens in one place.

## Rules

1. **Follow the structure** below, top to bottom. Leave out the parts a page doesn't need, but
   don't add other kinds of page header, hero or eyebrow chip (e.g. a small "XP automation"
   pill above the title).
2. **Icons have no background.** No `bg-*` box, circle or tile around an icon: just the icon in
   `text-primary` (or `text-muted-foreground` for secondary icons).
3. **Icon sizes scale with the screen.** Use responsive sizes, never a single fixed size for
   decorative icons:
   - page title icon: `h-6 w-6 sm:h-8 sm:w-8 lg:h-12 lg:w-12` (built into `FeaturePageHeader`)
   - empty state icon: `size-6 sm:size-8` (built into `FeatureEmptyState`)
   - stat card icon: `size-5 sm:size-6` (built into `FeatureStatCard`)
   - icons inside buttons and badges keep the component defaults (`h-3 w-3` in badges).
4. **Borders use `border-border`.** Every card, box, divider, table wrapper or tile with a border
   uses `className="border-border"` (plus `border`, `border-b`, `border-dashed`, … as needed).
   No opacity variants (`border-border/60`), no colored borders (`border-warning/40`,
   `border-primary/30`), no `border-gray-*`. A selected or focused state may change the border
   color; the resting state is `border-border`.

## Structure

```
FeaturePageHeader      icon + title (+ badge)        actions on the right
  description

UpgradeBanner          only when the page is locked or a Free plan has a reason to upgrade

FeatureStatCard row    optional: grid of 2–4 number tiles

FeatureSectionCard     title (+ count badge) + description     header actions (Refresh, Add…)
  toolbar              filters / tabs / search, inside the card body (p-4 sm:p-6)
  content              table, grid or form
  FeatureEmptyState    dashed box when there is nothing to show

(more FeatureSectionCards for further sections)
```

### Header

```tsx
<FeaturePageHeader
  icon={Sparkles}
  title={t("…title")}
  badge={<ProFeatureBadge />} // Pro-only page; or <PlanTierBadge tier={…} />; or omit
  description={t("…description")}
  actions={<Button variant="destructive">…</Button>} // e.g. Disable Feature, Reset, Export
/>
```

- `icon` is the same icon the sidebar uses for the page (`iconFeatureMap` in
  `src/layouts/full/vertical/sidebar/render-sidebar-items.tsx`).
- Title is `text-primary`, from the header component. Don't restyle it.
- Primary page actions (Disable Feature, Reset, Export) go in `actions`; give buttons
  `className="w-full sm:w-auto"` so they stack on phones.

### Upgrade banner

```tsx
{locked && (
  <UpgradeBanner title={…} description={…} actionLabel={t('…upgrade')} />
)}
```

It links to `/premium`. Pass `icon={Crown}` for an upsell that isn't a lock (e.g. bigger
limits on Pro).

### Stat row

```tsx
<div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
  <FeatureStatCard
    icon={Inbox}
    label={t("…pending")}
    value={count}
    hint={t("…")}
  />
</div>
```

### Section card

```tsx
<FeatureSectionCard
  title={t('…jobs_title')}
  count={`${used}/${limit}`}       // optional small badge; countFull turns it red
  description={t('…jobs_description')}
  actions={items.length > 0 && addButton}
>
  {items.length === 0 ? (
    <FeatureEmptyState icon={Sparkles} title={…} hint={…} action={addButton} />
  ) : (
    <div className="p-4 sm:p-6">…</div>
  )}
</FeatureSectionCard>
```

- The card body has no padding of its own: wrap content in `p-4 sm:p-6`, except a table, which
  runs edge to edge (see the table in `auto-roles.tsx`: first and last cells get `pl-8`/`pr-8`).
- Filters, tabs and search go in a toolbar row at the top of the body, not in the card header.
- When the list is empty, show `FeatureEmptyState` with the "add" action, and keep the header
  action hidden until there is at least one item.
- An empty state inside a padded body (e.g. under filters, "no search results") uses `inset`.
- A card that is only a header (e.g. an "Active" switch in `actions`) leaves out `children`; the
  header then has no bottom border.

### Loading and errors

- Loading: `<DashboardPageSkeleton />` from `src/components/dashboard/dashboard-state.tsx`
  (or a skeleton shaped like the content inside the section card).
- Errors: `<DashboardState variant="error" title={…} actionLabel={t('…retry')} onAction={refetch} />`.

## Plan badges

- A Pro-only page puts `<ProFeatureBadge />` next to its title.
- A page whose limits depend on the plan shows the server's plan with `PlanTierBadge` /
  `GuildPlanBadge` from `src/components/ui/guild-plan-badge.tsx`.

## Checklist before finishing

- [ ] Header is `FeaturePageHeader`; no eyebrow chip, no custom `<h1>`.
- [ ] Every bordered element uses `border-border`; search for `border-border/`, `border-warning`,
      `border-primary/` and `border-gray` in the file.
- [ ] No icon sits on a background (`bg-*` + `rounded` around an icon).
- [ ] No icon or image icon has a border: no `border`, `ring` or inset `boxShadow` around it.
- [ ] Image icons (server icons, avatars) are sized to the text beside them, not left at the
      `Avatar` default `size-8`.
- [ ] Decorative icons use responsive sizes.
- [ ] New strings are in both `en.json` and `km.json` (`node scripts/check-locales.mjs`).
- [ ] `npx tsc --noEmit -p tsconfig.json` and `npx vp lint <files>` pass; `npx vp fmt <files>`.
- [ ] `node --test scripts/*.test.mjs scripts/*.test.cjs` passes. Some tests (e.g.
      `quest-alerts-draft`, `leveling-preview`) render a page and walk its element tree, so moving
      a control into a component slot like `actions` can break their lookups.
