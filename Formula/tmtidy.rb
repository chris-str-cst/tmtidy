class Tmtidy < Formula
  desc "Keep Time Machine lean by excluding build dirs, with decay-based cleanup"
  homepage "https://github.com/chris-str-cst/tmtidy"
  version "0.3.0"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/chris-str-cst/tmtidy/releases/download/v0.3.0/tmtidy-0.3.0-aarch64-apple-darwin.tar.gz"
      sha256 "b132989bd23ffe4e71e65c7ae1e108845dd95ac8c379e36116d150c83bf35e2f"
    end
    on_intel do
      url "https://github.com/chris-str-cst/tmtidy/releases/download/v0.3.0/tmtidy-0.3.0-x86_64-apple-darwin.tar.gz"
      sha256 "13526bc2459a6207ebd5ff8e9a0d94d00e7576ab261cddbcdc7169b7ecec5cd6"
    end
  end

  def install
    bin.install "tmtidy"
  end

  test do
    assert_match "tmtidy", shell_output("#{bin}/tmtidy --version")
  end
end
