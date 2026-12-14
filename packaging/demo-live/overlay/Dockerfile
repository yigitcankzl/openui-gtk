# One kiosk slot: TigerVNC Xvnc (X server + VNC, resizes to the viewer's window)
# + matchbox (keeps the one window fullscreen) + xsettingsd (GTK scale for HiDPI)
# + openui-gtk Workbench + websockify + noVNC client files only (taken from
# Ubuntu's novnc .deb without its nodejs/oslo dependencies).
FROM ubuntu:24.04

# To ship a new package: put the tarball next to this file, set OPENUI_PKG to its
# name and replace openui-gtk.sha256 with its "<sha256>  <name>" line.
ARG OPENUI_PKG=openui-gtk-0.2.0-linux-x86_64.tar.gz

ARG DEBIAN_FRONTEND=noninteractive
RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      tigervnc-standalone-server matchbox-window-manager xsettingsd libxss1 \
      python3-websockify \
      libgtk-4-1 libadwaita-1-0 libssl3t64 librsvg2-common \
      fonts-cantarell fonts-dejavu-core adwaita-icon-theme \
 && cd /tmp && apt-get download novnc \
 && dpkg -x novnc_*.deb /tmp/novnc && mkdir -p /opt/web \
 && mv /tmp/novnc/usr/share/novnc/core /tmp/novnc/usr/share/novnc/vendor /opt/web/ \
 && rm -rf /tmp/novnc* /var/lib/apt/lists/* /usr/share/doc/* /usr/share/man/* \
 && fc-cache -f

COPY ${OPENUI_PKG} openui-gtk.sha256 /tmp/pkg/
RUN cd /tmp/pkg && sha256sum -c openui-gtk.sha256 \
 && mkdir -p /opt/openui-gtk \
 && tar xzf "${OPENUI_PKG}" -C /opt/openui-gtk --strip-components=1 \
 && rm -rf /tmp/pkg \
 && useradd --uid 10001 --create-home --home-dir /home/demo --shell /usr/sbin/nologin demo \
 && mkdir -p /status && chown demo:demo /status

COPY slot/index.html /opt/web/index.html
COPY slot/session.sh slot/watch.py /usr/local/bin/

ENV HOME=/home/demo \
    XDG_DATA_HOME=/home/demo/.local/share \
    XDG_CONFIG_HOME=/home/demo/.config \
    XDG_CACHE_HOME=/home/demo/.cache \
    XDG_RUNTIME_DIR=/tmp/runtime-demo \
    DISPLAY=:0 \
    GDK_BACKEND=x11 \
    GSK_RENDERER=cairo \
    GTK_A11Y=none \
    NO_AT_BRIDGE=1 \
    ADW_DISABLE_PORTAL=1 \
    DBUS_SESSION_BUS_ADDRESS=disabled: \
    IDLE_MINUTES=15

USER demo
WORKDIR /home/demo
EXPOSE 6080
CMD ["/usr/local/bin/session.sh"]
