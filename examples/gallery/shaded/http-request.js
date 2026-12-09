function draw(t) {
  clear("#101827");
  rect(-5,-5,330,190,{linear:[0,0,0,1],stops:["#263449","#19273b","#0e192b"]});
  rect(8,8,304,164,shade("#314662","#23344b","#162236"));
  text(160,20,"HTTP request trace",16,"#fff","center");
  text(160,34,"30s: miss → database, then cache hit",9,"#9fb3cc","center");

  const nodes = [
    [34,78,"Browser"],[96,78,"Load balancer"],[165,58,"App 1"],
    [165,112,"App 2"],[239,58,"Cache"],[239,112,"Database"]
  ];
  for (let i=0;i<nodes.length;i++) {
    const [x,y,s]=nodes[i];
    rect(x-26,y-13,52,26,shade("#55758b","#354e66","#25364d"));
    line(x-20,y-11,x+20,y-11,"#7a8f9c",1);
    rect(x-23,y-8,2,3,"#b3cfba");
    text(x,y+3,s,s==="Load balancer"?7:9,"#fff","center");
  }
  line(60,78,70,78,"#7795b8",2); line(122,78,139,64,"#7795b8",2);
  line(122,78,139,103,"#7795b8",2); line(191,58,213,58,"#7795b8",2);
  line(191,112,213,112,"#7795b8",2); line(239,71,239,99,"#7795b8",2);

  const phase = t < 15 ? 0 : 1;
  const local = phase ? t-15 : t;
  const route = phase
    ? [[0,34,78],[2,96,78],[4,165,112],[6,239,58],[9,165,112],[11,96,78],[13,34,78]]
    : [[0,34,78],[2,96,78],[4,165,58],[6,239,58],[7,239,112],[8,165,58],[10,96,78],[12,34,78]];
  function track(q,a) {
    if (q<=a[0][0]) return [a[0][1],a[0][2]];
    for (let i=1;i<a.length;i++) if (q<=a[i][0]) {
      const p=a[i-1], n=a[i], k=(q-p[0])/(n[0]-p[0]);
      return [p[1]+(n[1]-p[1])*k,p[2]+(n[2]-p[2])*k];
    }
    return [a[a.length-1][1],a[a.length-1][2]];
  }
  const [px,py]=track(local,route);
  circle(px,py,6,phase?shade("#d3f4cc","#76c4a2","#50778c","round"):shade("#fff1ac","#eab26a","#9c6470","round"));
  text(160,148,phase?"Request 2: CACHE HIT":"Request 1: CACHE MISS → DB",11,phase?"#72e0a5":"#ffd166","center");
  text(160,162,phase?"~12s total, cache served":"~12s total, DB lookup included",9,"#b9c9dc","center");
}
