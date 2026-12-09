function draw(t) {
  clear("#12152d");
  // Small, fixed clusters of stars sit at different depths in the plum sky.
  for (let i = 0; i < 96; i++) {
    const x = (i * 73 + i*i*11) % 319, y = (i * 41 + i*i*7) % 179;
    rect(x, y, i % 11 === 0 ? 2 : 1, 1, ["#546085","#817798","#c6b7b6"][i%3]);
    if (i%19 === 0) { line(x-2,y,x+2,y,"#aaa2b4",1); line(x,y-2,x,y+2,"#aaa2b4",1); }
  }
  const orbit = t*.9, mx = Math.round(161 + 91*Math.cos(orbit)), my = Math.round(90 + 29*Math.sin(orbit));
  function moon() {
    const rock = [0x3a324c,0x584767,0x897087,0xc09ba3,0xe4c5b8,0xffe1c4];
    bitmap(mx-11,my-11,23,23,(x,y)=>{
      const u=(x-11)/11, v=(y-11)/11, zz=1-u*u-v*v;
      if (zz<0) return null;
      const crater = [[7,8,3],[14,14,2.5],[13,4,1.6]].find(([a,b,r])=>(x-a)**2+(y-b)**2<r*r);
      const light=-.61*u-.45*v+.60*Math.sqrt(zz);
      const tone=Math.floor((light+.80)*3.4)+(crater ? (x<crater[0] ? -2 : -1) : 0);
      return rock[Math.max(0,Math.min(5,tone))];
    });
  }
  if (Math.sin(orbit)<0) moon();
  const ocean=[0x1b234d,0x263b69,0x285780,0x357e9c,0x51aab6,0x8ed3cb];
  const land=[0x29374e,0x375957,0x4b795d,0x77a16c,0xb1c582,0xe3d6a4];
  const clouds=[0x374461,0x566482,0x8096a6,0xacb9bc,0xd4d8c9,0xfcf0d1];
  bitmap(111,41,99,99,(x,y)=>{
    const u=(x-49)/48.5,v=(y-49)/48.5, zz=1-u*u-v*v;
    if(zz<0) return null;
    const z=Math.sqrt(zz), lon=Math.atan2(u,z)+t*.46, lat=Math.asin(v);
    const terrain=Math.sin(3*lon+2*Math.sin(3*lat))+.63*Math.cos(5*lat-2*lon)+.31*Math.sin(9*lon+7*lat);
    const cloud=Math.sin(8*lat+2*Math.sin(3*lon+.56*t))+.42*Math.cos(11*lon+5*lat);
    const light=-.64*u-.48*v+.57*z;
    const grain=(((x*3+y*7)%11)<3 ? .07 : 0);
    const level=Math.max(0,Math.min(5,Math.floor((light+.49+grain)*3.85)));
    if(z<.16 && light>.06) return 0xacded6;
    const surface=cloud>1.09 ? clouds : terrain>.24 ? land : ocean;
    return surface[level];
  });
  if (Math.sin(orbit)>=0) moon();
}
