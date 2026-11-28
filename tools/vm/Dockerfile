FROM alpine:3.24.3

RUN apk add --no-cache qemu-system-x86_64 qemu-img
USER 65534:65534
ENTRYPOINT ["qemu-system-x86_64"]
