import { useState } from "react";
import { KeyRound, Loader2 } from "@/components/icons";

import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { web } from "@/lib/web";

export function LoginPage() {
  const [token, setToken] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  return (
    <div className="grid min-h-full place-items-center overflow-auto bg-background p-4">
      <div className="pointer-events-none fixed inset-0 bg-[radial-gradient(ellipse_at_top,oklch(0.74_0.13_182/0.14),transparent_60%)]" />
      <Card className="relative w-full max-w-sm">
        <CardHeader className="items-center text-center">
          <img src="/logo.png" alt="" className="mx-auto mb-2 size-12 rounded-xl" />
          <CardTitle className="text-xl">NovaScreen</CardTitle>
          <CardDescription>Sharper tutorial videos for TikTok, YouTube and Discord.</CardDescription>
        </CardHeader>
        <CardContent>
          <form
            className="space-y-4"
            onSubmit={async (e) => {
              e.preventDefault();
              setBusy(true);
              setError("");
              try {
                await web.login(token.trim());
                location.replace("/");
              } catch (err) {
                setError((err as Error).message || "Could not log in");
                setBusy(false);
              }
            }}
          >
            <div className="space-y-1.5">
              <Label htmlFor="token">Access token</Label>
              <Input
                id="token"
                type="password"
                autoComplete="current-password"
                autoFocus
                required
                className="font-mono"
                value={token}
                onChange={(e) => setToken(e.target.value)}
                aria-invalid={!!error}
              />
              <p className="text-xs text-muted-foreground">
                Printed when the server starts, and kept in <code className="rounded bg-muted px-1">token.txt</code> in the server's data folder.
              </p>
            </div>
            {error && <p className="text-sm text-destructive">{error}</p>}
            <Button type="submit" className="w-full" disabled={busy || !token.trim()}>
              {busy ? <Loader2 className="animate-spin" /> : <KeyRound />} Log in
            </Button>
          </form>
        </CardContent>
      </Card>
    </div>
  );
}
