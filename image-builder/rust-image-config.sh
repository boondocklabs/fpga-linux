# Load settings for the selected board before deriving package paths.
source "$base/board-settings.sh"
load_board_settings "${board:-de0-nano-soc}" || return 1
kernel_version=$board_kernel_version
kernel_release="$kernel_version$board_kernel_suffix"
kernel_package_version="$kernel_version-$board_kernel_revision"
kernel_deb="$base/$board_kernel_output/linux-image-${kernel_release}_${kernel_package_version}_${board_debian_arch:-armhf}.deb"
kernel_headers_deb="$base/$board_kernel_output/linux-headers-${kernel_release}_${kernel_package_version}_${board_debian_arch:-armhf}.deb"
loader_deb="$base/output/${board_loader_package:-}_${board_loader_version:-}_armhf.deb"
