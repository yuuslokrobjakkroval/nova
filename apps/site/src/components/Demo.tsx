import { PlatformChip } from 'src/components/ui'
import './demo.css'

/** A mock code editor, drawn with bars. Rendered three times: the 16:9 recording, and the blurred
 *  background and zooming camera inside the phone. */
function Screen({ hidden = false }: { hidden?: boolean }) {
  return (
    <div className="screen" aria-hidden={hidden || undefined}>
      <div className="s-title">
        <i />
        <i />
        <i />
        <span className="tab on" />
        <span className="tab" />
        <span className="run">▶ Run</span>
      </div>
      <div className="s-side">
        <b />
        <b className="w2" />
        <b className="w3" />
        <b className="w2" />
        <b />
        <b className="w3" />
        <b className="w2" />
      </div>
      <div className="s-code">
        <p>
          <em className="k w1" />
          <em className="f w3" />
          <em className="w1" />
        </p>
        <p className="in">
          <em className="k w1" />
          <em className="v w3" />
          <em className="s w4" />
          <em className="w3" />
          <em className="f w2" />
        </p>
        <p className="in">
          <em className="f w4" />
          <em className="w2" />
        </p>
        <p className="in2">
          <em className="v w2" />
          <em className="s w5" />
          <em className="w4" />
        </p>
        <p className="in">
          <em className="k w1" />
          <em className="f w3" />
        </p>
        <p>
          <em className="w1" />
        </p>
        <p>
          <em className="k w1" />
          <em className="f w2" />
          <em className="w3" />
        </p>
        <p className="in">
          <em className="v w4" />
          <em className="w2" />
          <em className="s w5" />
        </p>
        <div className="mini">
          <b />
          <b className="m2" />
          <b className="m3" />
          <b />
          <b className="m2" />
          <b className="hl" />
          <b className="m3" />
          <b />
          <b className="m2" />
          <b className="m3" />
        </div>
      </div>
      <div className="s-term">
        <p className="cmd">
          <span>$</span> cargo run
        </p>
        <p>
          <em className="g w4" />
        </p>
        <p>
          <em className="g w3" />
          <em className="w2" />
        </p>
        <p>
          <em className="ok w2" />
        </p>
      </div>
      <span className="ring r1" />
      <span className="ring r2" />
      <svg className="cursor" viewBox="0 0 16 22" aria-hidden="true">
        <path
          d="M1 1v17l4.3-4.1 2.8 6.4 2.9-1.3-2.8-6.2H14z"
          fill="#fff"
          stroke="#111"
          strokeWidth="1.3"
          strokeLinejoin="round"
        />
      </svg>
    </div>
  )
}

export function Demo() {
  return (
    <div
      className="demo"
      role="img"
      aria-label="A screen recording on the left and the same recording as a 9:16 video that zooms in on each click on the right"
    >
      <figure className="desk">
        <div className="frame-bar">
          <span className="rec">
            <i /> REC 00:42
          </span>
          <span>Your screen · 16:9</span>
        </div>
        <div className="viewport">
          <Screen />
        </div>
      </figure>

      <div className="demo-arrow" aria-hidden="true">
        <svg viewBox="0 0 48 24">
          <path
            d="M2 12h40m-8-8 8 8-8 8"
            fill="none"
            stroke="currentColor"
            strokeWidth="2"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
        <span>NovaScreen</span>
      </div>

      <figure className="phone">
        <div className="viewport phone-view">
          <div className="bg">
            <Screen hidden />
          </div>
          <div className="cam">
            <Screen hidden />
          </div>
          <div className="caption">
            <span>run it with</span> <b>cargo run</b>
          </div>
        </div>
        <figcaption>
          <PlatformChip platform="tiktok" />
          1080×1920 · auto-zoom
        </figcaption>
      </figure>
    </div>
  )
}
