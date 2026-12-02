source "$base/board-settings.sh"
# Read a data-only profile. Never source a file containing credentials.
load_image_profile() {
    local profile=$1
    local line
    local -a values=()
    board=de0-nano-soc
    image_hostname=de10-nano
    image_user=fuzz
    image_password_hash='!'
    image_root_hash=
    image_key=
    ssh_password=no
    if [[ -z $profile ]]; then
        [[ -s $base/authorized_keys ]] || {
            echo 'Provide an image profile or the legacy authorized_keys file.' >&2
            return 1
        }
        load_board_settings "$board"
        return
    fi
    [[ -r $profile ]] || { echo "Cannot read image profile: $profile" >&2; return 1; }
    while IFS= read -r line || [[ -n $line ]]; do
        values+=("$line")
    done < "$profile"
    if [[ ${#values[@]} != 5 && ${#values[@]} != 6 ]]; then
        echo 'Invalid image profile. Regenerate it with fpga-builder.' >&2
        return 1
    fi
    board=${values[0]}
    image_hostname=${values[1]}
    image_user=${values[2]}
    image_password_hash=${values[3]}
    image_key=${values[4]}
    image_root_hash=${values[5]:-}
    local hash_pattern='^\$6\$[./a-zA-Z0-9]{1,16}\$[./a-zA-Z0-9]{86}$'
    if ! load_board_settings "$board" ||
       [[ ! $image_hostname =~ ^[a-zA-Z0-9]([a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?$ ]] ||
       [[ ! $image_user =~ ^[a-z][a-z0-9_-]{0,31}$ || $image_user == root ]] ||
       [[ ! $image_password_hash =~ $hash_pattern ]] ||
       [[ -n $image_root_hash && ! $image_root_hash =~ $hash_pattern ]]; then
        echo 'Invalid board, hostname, username, or password hash in the image profile.' >&2
        return 1
    fi
    if [[ -z $image_key ]]; then
        ssh_password=yes
    elif [[ $image_key =~ [[:cntrl:]] || ! $image_key =~ ^(ssh-|ecdsa-|sk-) ]] ||
         ! printf '%s\n' "$image_key" | ssh-keygen -lf /dev/stdin >/dev/null; then
        echo 'Invalid SSH public key in the image profile.' >&2
        return 1
    fi
}

image_basename() {
    printf '%s\n' "$board_image"
}
