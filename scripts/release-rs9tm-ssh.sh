# Shared transport for staging, checksums and Ansible. Source from Bash.
if [[ -n ${FACTORY_RELEASE_ID:-} ]]; then
    [[ ${FACTORY_INPUT_SSH_RS9TM_HOST:-} =~ ^[a-zA-Z0-9][a-zA-Z0-9.-]*$ &&
       ${FACTORY_INPUT_SSH_RS9TM_USER:-} =~ ^[a-zA-Z_][a-zA-Z0-9_.-]*$ &&
       ${FACTORY_INPUT_SSH_RS9TM_PORT:-} =~ ^[1-9][0-9]{0,4}$ &&
       -s ${YOLOFORGE_RELEASE_SSH_KEY_FILE:-/dev/null} ]] &&
        (( FACTORY_INPUT_SSH_RS9TM_PORT <= 65535 )) || {
        printf '%s\n' 'Ungültige oder fehlende Factory-SSH-Eingaben für rs9tm.' >&2
        exit 1
    }
    host=$FACTORY_INPUT_SSH_RS9TM_HOST
    ssh_options=(-F /dev/null -i "$YOLOFORGE_RELEASE_SSH_KEY_FILE"
        -o BatchMode=yes -o PreferredAuthentications=publickey -o IdentitiesOnly=yes -o IdentityAgent=none
        -o StrictHostKeyChecking=yes -o "User=$FACTORY_INPUT_SSH_RS9TM_USER"
        -o "Port=$FACTORY_INPUT_SSH_RS9TM_PORT")
else
    host=rs9tm
    ssh_options=(-o BatchMode=yes)
fi
ssh=(ssh "${ssh_options[@]}" "$host")
scp=(scp "${ssh_options[@]}")
