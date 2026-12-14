# The live-model gate: Python standard library only, no packages installed.
FROM python:3.12-alpine
RUN adduser -D -u 10002 gate && mkdir -p /state && chown gate /state
COPY gate.py /opt/gate/gate.py
USER gate
ENV GATE_STATE=/state/gate.json PYTHONUNBUFFERED=1
EXPOSE 8088
CMD ["python3", "-I", "/opt/gate/gate.py"]
