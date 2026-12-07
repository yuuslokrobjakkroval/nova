import { Download } from "@/components/icons";

import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { useStore } from "@/lib/store";

/** Browser mode: play an export in the page before downloading it. */
export function Player() {
  const player = useStore((s) => s.player);
  const close = () => useStore.setState({ player: null });
  return (
    <Dialog open={!!player} onOpenChange={(v) => !v && close()}>
      <DialogContent className="max-h-[95vh] gap-3 p-3 sm:max-w-4xl">
        <DialogHeader className="flex-row items-center gap-3 pr-8">
          <DialogTitle className="min-w-0 flex-1 truncate text-sm">{player?.title}</DialogTitle>
          {player && (
            <Button variant="outline" size="sm" asChild>
              <a href={player.url.replace("?inline=1", "")} download>
                <Download /> Download
              </a>
            </Button>
          )}
        </DialogHeader>
        {player && <video key={player.url} src={player.url} controls autoPlay playsInline className="max-h-[80vh] w-full rounded-lg bg-black" />}
      </DialogContent>
    </Dialog>
  );
}
